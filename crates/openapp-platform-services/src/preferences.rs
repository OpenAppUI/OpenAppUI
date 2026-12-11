//! First-party preferences / key-value store.
//!
//! [`Preferences`] is the synchronous, on-disk KV store — the IO half of
//! persisted settings. The reactive wrapper that ties a `Signal` to this
//! store lives in `openapp-widget`; this module ships only the on-disk
//! service.
//!
//! # The string/bytes byte-map (SSOT) — no serde in the default build
//!
//! Internally the store is a [`std::collections::BTreeMap`]`<String, Vec<u8>>`:
//! keys are arbitrary UTF-8 `String`, values are raw `Vec<u8>`. `BTreeMap` (not
//! `HashMap`) keeps the serialized file **deterministic / stable-ordered** so a
//! save produces no spurious diffs.
//!
//! The **string layer is a thin veneer over the byte layer** (the SSOT decision):
//! [`Preferences::set_str`] stores `val.as_bytes().to_vec()`; [`Preferences::get_str`]
//! reads the bytes and decodes with `String::from_utf8(..).ok()` (returns `None`
//! on invalid UTF-8, never panics). [`Preferences::set_bytes`] /
//! [`Preferences::get_bytes`] touch the same map directly. So there is ONE
//! encoding path, with the optional typed `serde` veneer (below) routing through
//! the SAME byte layer.
//!
//! # Serde-free on-disk encoding (settled)
//!
//! The whole point is **no serde dependency for the store itself**. The on-disk format is a hand-written, length-prefixed `key → bytes`
//! record stream — binary, **band-aid-immune to value content**: a key or value
//! containing a newline / a delimiter byte / an embedded NUL cannot corrupt the
//! parse (which an escaped-line / delimiter scheme risks). Layout:
//!
//! ```text
//! file   := MAGIC(4) ++ VERSION(1) ++ record*
//! record := u32_le(key_len) ++ key_bytes ++ u32_le(val_len) ++ val_bytes
//! ```
//!
//! A 4-byte magic header + 1-byte version makes a future format bump detectable.
//! A file with the right magic and a version byte this build does not know (a
//! store written by a NEWER build) is returned to the app as
//! [`PreferencesError::UnknownVersion`] — never silently reset, because the next
//! write would flush an empty store over the newer file. The app decides: keep
//! running without the store, or start over with [`Preferences::reset`]. A
//! corrupt file is also rejected, including truncated records and duplicate keys.
//! Only a missing file creates an empty store; recovery requires an explicit reset.
//!
//! Encoding two byte slices with a length prefix needs ZERO dependencies — pure
//! `Vec<u8>` + `u32::to_le_bytes`, identical in spirit to the hand-rolled lockfile
//! path (no `dirs` crate) the framework already ships.
//!
//! # Atomicity rides C3
//!
//! Each `set_*` reloads the latest persisted map and merges pending local keys,
//! and flushes through C3's atomic writer. One process-wide write lock covers
//! the read/merge/replace sequence across independently loaded handles. Reads
//! retain the handle's snapshot until its next write or an explicit reload.
//! Failed writes retain pending keys for the next write; successful commits clear them.
//! Cross-process read/modify/write coordination is not provided.
//!
//! Each `set_*` flushes the WHOLE merged map through C3's atomic writer
//! (`crate::filesystem::write_file_std` — sibling-temp + `fs::rename`), so a crash mid-flush leaves the prior file intact. `Preferences` adds
//! key transactions serialize competing handles; file replacement inherits C3's atomicity. The path is resolved via
//! [`crate::app_data_dir`] (C3) so the store lives under
//! `~/Library/Application Support/<app_id>/` on macOS.
//!
//! # Ownership model
//!
//! [`Preferences::load`] returns an OWNED `Self` (or the typed
//! [`PreferencesError`]) the consumer holds; `set_*` take
//! `&mut self` (reload, merge one key, then atomic-flush). Reads are owned
//! snapshots, with NO hidden store registry or cached singleton (like the
//! stateless services that hand the caller a concrete value). `&mut self` on the
//! setters is also what distinguishes a write (mutates + flushes) from a read
//! (`&self`) in the type signature.
//!
//! # Typed access (optional `serde` feature)
//!
//! Typed `get::<T>()` / `set::<T>()` are ADDITIVE and feature-gated behind
//! this crate's `serde` feature (the umbrella's default `typed-preferences`
//! feature turns it on). They live in a `#[cfg(feature = "serde")]` impl block and
//! route through the SAME `set_bytes` / `get_bytes` byte layer (SSOT).
//!
//! Pure OS-side IO in `openapp-platform-services`, with no upward dependency.

use crate::app_dir::app_data_dir;
use crate::filesystem::write_file_std;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The on-disk file name the KV store flushes to under `app_data_dir(app_id)`.
const PREFS_FILE_NAME: &str = "preferences.kv";

// Serialize read/modify/replace key transactions across handles in this process.
// No store registry: handles retain their owned snapshots and refresh on writes.
static WRITE_TRANSACTION: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 4-byte magic header identifying the serde-free preferences record stream.
const PREFS_MAGIC: &[u8; 4] = b"OAKV";

/// Format version byte (bump on a wire-format change; an unknown version is
/// [`PreferencesError::UnknownVersion`], returned to the app).
const PREFS_VERSION: u8 = 1;

/// Why [`Preferences::load`] did not hand back a store.
///
/// Exhaustive (policy P5: an OUTPUT enum the app matches): a new reason is a
/// compile error in the app's `match`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreferencesError {
    /// The file is malformed. No partial contents are accepted.
    Corrupt,
    /// The storage path could not be resolved or read.
    Unavailable(String),
    /// The store on disk was written in a format version this build does not
    /// read (most often by a newer build of the app). Nothing was decoded and
    /// the file is untouched; [`Preferences::reset`] starts over with an empty
    /// store in the `supported` version.
    UnknownVersion {
        /// The version byte in the file.
        found: u8,
        /// The version this build reads and writes.
        supported: u8,
    },
    /// A `try_*` write did not reach the disk. The value stays pending for
    /// [`Preferences::try_flush`].
    NotCommitted,
    /// The caller's check refused a [`Preferences::try_set_bytes_checked`]
    /// write; the text is the check's own reason.
    Rejected(String),
}

impl std::fmt::Display for PreferencesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupt => f.write_str("the preferences store is corrupt"),
            Self::Unavailable(message) => write!(f, "preferences unavailable: {message}"),
            Self::NotCommitted => f.write_str("the preferences write was not committed"),
            Self::Rejected(reason) => write!(f, "the preferences write was refused: {reason}"),
            Self::UnknownVersion { found, supported } => write!(
                f,
                "the preferences store is format version {found}; this build reads version {supported}"
            ),
        }
    }
}

impl std::error::Error for PreferencesError {}

/// First-party preferences / key-value store (string + bytes), persisted to a
/// serde-free, length-prefixed record stream under `app_data_dir(app_id)` and
/// atomic-flushed on every write via C3's `write_file` (sibling-temp +
/// `fs::rename`).
///
/// See the module docs for the on-disk format, the SSOT byte-map, the ownership
/// model, and the optional `serde` typed veneer.
pub struct Preferences {
    /// Remembered so each `set_*` flushes back to the SAME `app_data_dir(app_id)`
    /// path.
    app_id: String,
    /// The SSOT byte layer. Keys are arbitrary UTF-8 `String`; values are raw
    /// bytes. `BTreeMap` so the serialized file is deterministic / stable-ordered.
    map: BTreeMap<String, Vec<u8>>,
    pending: BTreeMap<String, Vec<u8>>,
}

impl Preferences {
    /// Load the persisted KV file, or an empty store if the file is absent.
    ///
    /// Corrupt, unsupported, or unreadable stores return an error and remain
    /// untouched. Use [`Self::reset`] only when explicitly discarding the file.
    pub fn load(app_id: &str) -> Result<Self, PreferencesError> {
        let path = prefs_path(app_id).map_err(|e| PreferencesError::Unavailable(e.to_string()))?;
        let map = match std::fs::read(&path) {
            Ok(bytes) => decode(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(PreferencesError::Unavailable(error.to_string())),
        };
        Ok(Self {
            app_id: app_id.to_string(),
            map,
            pending: BTreeMap::new(),
        })
    }

    /// Start over: an EMPTY store for `app_id`, flushed at once in the current
    /// format version, replacing whatever file was there (an unknown-version
    /// store included). The app's answer to [`PreferencesError::UnknownVersion`]
    /// when it chooses to drop the newer store; a flush failure is logged and
    /// degraded like every other write.
    pub fn reset(app_id: &str) -> Self {
        let _transaction = WRITE_TRANSACTION.lock().unwrap_or_else(|e| e.into_inner());
        let store = Self {
            app_id: app_id.to_string(),
            map: BTreeMap::new(),
            pending: BTreeMap::new(),
        };
        store.flush();
        store
    }

    /// Read the string value for `key`, or `None` if the key is absent OR its
    /// stored bytes are not valid UTF-8 (graceful — never panics).
    pub fn get_str(&self, key: &str) -> Option<String> {
        self.map
            .get(key)
            .and_then(|bytes| String::from_utf8(bytes.clone()).ok())
    }

    /// Set the string value for `key` (stored as `val.as_bytes()` in the SSOT byte
    /// layer), then atomic-flush the whole store to disk.
    pub fn set_str(&mut self, key: &str, val: &str) {
        self.set_bytes(key, val.as_bytes());
    }

    /// Read the raw byte value for `key`, or `None` if absent. The length-prefixed
    /// encoding round-trips arbitrary bytes (incl. non-UTF8 / embedded NUL /
    /// newline) that a string format would corrupt.
    pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>> {
        self.map.get(key).cloned()
    }

    /// Set the raw byte value for `key`, then atomic-flush the whole store to
    /// disk.
    pub fn set_bytes(&mut self, key: &str, val: &[u8]) {
        self.map.insert(key.to_owned(), val.to_vec());
        self.pending.insert(key.to_owned(), val.to_vec());
        self.persist_pending(write_file_std);
    }

    /// Set bytes through the existing merge/commit path and report whether they
    /// reached disk. Pending values are retained on failure for a later retry.
    pub fn try_set_bytes(&mut self, key: &str, val: &[u8]) -> Result<(), PreferencesError> {
        self.set_bytes(key, val);
        if self.pending.contains_key(key) {
            Err(PreferencesError::NotCommitted)
        } else {
            Ok(())
        }
    }

    /// Whether a write is still awaiting a successful atomic commit.
    pub fn has_pending_writes(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Retry pending writes through the same merge/atomic-commit path.
    pub fn try_flush(&mut self) -> Result<(), PreferencesError> {
        if !self.pending.is_empty() {
            self.persist_pending(write_file_std);
        }
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(PreferencesError::NotCommitted)
        }
    }

    /// Validate the latest stored value under the in-process commit lock before
    /// replacing it. A rejected/failed guarded write is not queued for an
    /// unguarded retry; callers retain their model and call this method again.
    /// Like all Preferences writes, this is not a cross-process locking protocol.
    ///
    /// `check` sees only the value stored under `key` (`None` when absent),
    /// never another key. The commit it guards is this handle's whole pending
    /// set, as for every write: keys an earlier failed write left pending
    /// ([`Self::has_pending_writes`]) are committed together with `key` when
    /// the check passes, and stay pending, uncommitted, when it refuses or the
    /// write fails.
    pub fn try_set_bytes_checked(
        &mut self,
        key: &str,
        val: &[u8],
        check: impl FnOnce(Option<&[u8]>) -> Result<(), PreferencesError>,
    ) -> Result<(), PreferencesError> {
        let previous = self.pending.insert(key.to_owned(), val.to_vec());
        let result = self.persist_pending_checked(write_file_std, |current| {
            check(current.get(key).map(Vec::as_slice))
        });
        if result.is_err() {
            match previous {
                Some(value) => {
                    self.pending.insert(key.to_owned(), value);
                }
                None => {
                    self.pending.remove(key);
                }
            }
        }
        result
    }

    /// Remove `key` from the store and commit, reporting whether the removal
    /// reached disk. The per-key way out when one stored value is damaged or
    /// refused (a workspace payload, a record another build wrote):
    /// [`Self::reset`] empties every key of the application instead.
    ///
    /// A pending write of `key` on this handle is dropped; other pending keys
    /// are committed with the removal, as for every write. Removing an absent
    /// key succeeds. A failed removal is not queued: call this method again.
    ///
    /// # Errors
    /// [`PreferencesError::Corrupt`] / [`PreferencesError::UnknownVersion`]
    /// when the store file itself cannot be decoded (only [`Self::reset`]
    /// recovers that), [`PreferencesError::Unavailable`] when it cannot be
    /// read or written.
    pub fn try_remove(&mut self, key: &str) -> Result<(), PreferencesError> {
        self.pending.remove(key);
        self.commit(write_file_std, |current| {
            current.remove(key);
            Ok(())
        })
    }

    // One merge/commit path, with a writer parameter for deterministic I/O-failure tests.
    fn persist_pending(
        &mut self,
        write: impl FnOnce(&std::path::Path, &[u8]) -> Result<(), openapp_platform::PlatformError>,
    ) {
        if let Err(error) = self.persist_pending_checked(write, |_| Ok(())) {
            log::warn!("Preferences: {error}; retaining pending changes for the next write");
        }
    }

    fn persist_pending_checked(
        &mut self,
        write: impl FnOnce(&std::path::Path, &[u8]) -> Result<(), openapp_platform::PlatformError>,
        check: impl FnOnce(&BTreeMap<String, Vec<u8>>) -> Result<(), PreferencesError>,
    ) -> Result<(), PreferencesError> {
        self.commit(write, |current| check(current))
    }

    /// The one read/merge/replace transaction: `edit` sees (and may change)
    /// the latest persisted map before the pending keys are merged over it.
    fn commit(
        &mut self,
        write: impl FnOnce(&std::path::Path, &[u8]) -> Result<(), openapp_platform::PlatformError>,
        edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>) -> Result<(), PreferencesError>,
    ) -> Result<(), PreferencesError> {
        let unavailable = |e: &dyn std::fmt::Display| PreferencesError::Unavailable(e.to_string());
        let _transaction = WRITE_TRANSACTION.lock().unwrap_or_else(|e| e.into_inner());
        let path = prefs_path(&self.app_id).map_err(|e| unavailable(&e))?;
        let mut current = match std::fs::read(&path) {
            Ok(bytes) => decode(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(unavailable(&error)),
        };
        edit(&mut current)?;
        current.extend(self.pending.clone());
        write(&path, &encode(&current)).map_err(|e| unavailable(&e))?;
        self.map = current;
        self.pending.clear();
        Ok(())
    }

    /// Re-serialize the WHOLE map and write it atomically (the single persistence
    /// convergence point both `set_str` and `set_bytes` route through, so every
    /// write path persists uniformly and inherits C3's atomicity). A flush failure
    /// is logged and degraded — the in-memory map already carries the new value, so
    /// the live `Preferences` instance is still correct; only the on-disk copy is
    /// stale.
    fn flush(&self) {
        let path = match prefs_path(&self.app_id) {
            Ok(p) => p,
            Err(e) => {
                log::warn!(
                    "Preferences::flush: cannot resolve app_data_dir for app_id={:?} ({e}); \
                     the in-memory store is updated but NOT persisted",
                    self.app_id
                );
                return;
            }
        };
        let bytes = encode(&self.map);
        if let Err(e) = write_file_std(&path, &bytes) {
            log::warn!(
                "Preferences::flush: atomic write to {} failed ({e}); the in-memory store is \
                 updated but NOT persisted",
                path.display()
            );
        }
    }
}

/// The on-disk preferences file path = `app_data_dir(app_id).join(PREFS_FILE_NAME)`.
fn prefs_path(app_id: &str) -> Result<PathBuf, openapp_platform::PlatformError> {
    Ok(app_data_dir(app_id)?.join(PREFS_FILE_NAME))
}

/// Serialize the byte-map into the length-prefixed record stream:
/// `MAGIC(4) ++ VERSION(1) ++ [ u32_le(key_len) ++ key ++ u32_le(val_len) ++ val ]*`.
///
/// `BTreeMap` iteration is ordered, so the output is deterministic (stable across
/// saves). Pure `Vec<u8>` + `u32::to_le_bytes` — zero dependencies.
fn encode(map: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(PREFS_MAGIC);
    out.push(PREFS_VERSION);
    for (key, val) in map {
        let key_bytes = key.as_bytes();
        out.extend_from_slice(&(key_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(key_bytes);
        out.extend_from_slice(&(val.len() as u32).to_le_bytes());
        out.extend_from_slice(val);
    }
    out
}

/// Inverse of [`encode`]. Reject the entire file on corruption so a later
/// write cannot replace unrecognized or partially decoded contents.
fn decode(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, PreferencesError> {
    let mut map = BTreeMap::new();

    if bytes.len() < 5 || &bytes[0..4] != PREFS_MAGIC {
        return Err(PreferencesError::Corrupt);
    }
    if bytes[4] != PREFS_VERSION {
        return Err(PreferencesError::UnknownVersion {
            found: bytes[4],
            supported: PREFS_VERSION,
        });
    }

    let mut i = 5;
    loop {
        // End-of-stream: cleanly consumed the last record.
        if i == bytes.len() {
            break;
        }
        let key_len = read_u32_le(bytes, i).ok_or(PreferencesError::Corrupt)?;
        i += 4;
        let key_end = match i.checked_add(key_len as usize) {
            Some(end) if end <= bytes.len() => end,
            _ => return Err(PreferencesError::Corrupt),
        };
        let key_bytes = &bytes[i..key_end];
        i = key_end;

        let val_len = read_u32_le(bytes, i).ok_or(PreferencesError::Corrupt)?;
        i += 4;
        let val_end = match i.checked_add(val_len as usize) {
            Some(end) if end <= bytes.len() => end,
            _ => return Err(PreferencesError::Corrupt),
        };
        let val_bytes = bytes[i..val_end].to_vec();
        i = val_end;

        let key = std::str::from_utf8(key_bytes).map_err(|_| PreferencesError::Corrupt)?;
        if map.insert(key.to_string(), val_bytes).is_some() {
            return Err(PreferencesError::Corrupt);
        }
    }

    Ok(map)
}

/// Read a little-endian `u32` at offset `i`, or `None` if fewer than 4 bytes
/// remain (a truncated length prefix).
fn read_u32_le(bytes: &[u8], i: usize) -> Option<u32> {
    let slice = bytes.get(i..i + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Typed access (OFF-by-default `serde` feature). Routes through the SAME
/// `set_bytes` / `get_bytes` byte layer (SSOT) — the value is serialized with the
/// workspace-blessed `toml` serde format (`serde` is the "companion to toml" per
/// the workspace `Cargo.toml`; the exact precedent `openapp-paint` uses) into the
/// byte map and decoded back out, so typed and untyped access share ONE on-disk
/// encoding path. Pulls the ALREADY-PRESENT workspace `serde` + `toml`; adds NO new
/// workspace dependency.
///
/// `toml` requires the top-level document to be a TABLE, so the value is wrapped in
/// a single-field `{ v = <value> }` table before serialization and unwrapped on
/// read. This lets `get`/`set` accept ANY `T` (primitives, strings, structs,
/// sequences) uniformly — the wrapper is a `Preferences`-private encoding detail.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct TypedWrapper<T> {
    v: T,
}

#[cfg(feature = "serde")]
impl Preferences {
    /// Read `key`, decoding the stored toml bytes into `T`. Returns `None` if the
    /// key is absent, the bytes are not valid UTF-8/toml, or they do not decode
    /// into `T` (graceful — never panics).
    pub fn get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let bytes = self.get_bytes(key)?;
        let text = std::str::from_utf8(&bytes).ok()?;
        let wrapped: TypedWrapper<T> = toml::from_str(text).ok()?;
        Some(wrapped.v)
    }

    /// Encode `val` (toml, wrapped in a single-field table) and store it under
    /// `key` (routing through `set_bytes`, so it persists through the SAME atomic
    /// flush). A value that fails to serialize is logged and skipped (never
    /// panics).
    pub fn set<T: serde::Serialize>(&mut self, key: &str, val: &T) {
        match toml::to_string(&TypedWrapper { v: val }) {
            Ok(text) => self.set_bytes(key, text.as_bytes()),
            Err(e) => log::warn!(
                "Preferences::set: failed to serialize value for key={key:?} ({e}); not stored"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrips_str_and_bytes() {
        let mut map = BTreeMap::new();
        map.insert("unit".to_string(), b"C".to_vec());
        map.insert("blob".to_string(), vec![0xFF, 0x00, 0xFE, b'\n']);
        let decoded = decode(&encode(&map));
        assert_eq!(decoded, Ok(map));
    }

    #[test]
    fn decode_of_a_short_or_foreign_header_is_rejected() {
        assert_eq!(decode(b""), Err(PreferencesError::Corrupt));
        assert_eq!(decode(b"xx"), Err(PreferencesError::Corrupt));
        assert_eq!(decode(b"NOPE\x01"), Err(PreferencesError::Corrupt));
    }

    #[test]
    fn decode_of_an_unknown_version_is_the_typed_error() {
        // Right magic, a version this build does not read ⇒ returned, not reset.
        assert_eq!(
            decode(b"OAKV\x09"),
            Err(PreferencesError::UnknownVersion {
                found: 9,
                supported: PREFS_VERSION
            })
        );
        assert_eq!(
            decode(b"OAKV\x00"),
            Err(PreferencesError::UnknownVersion {
                found: 0,
                supported: PREFS_VERSION
            })
        );
    }

    #[test]
    fn decode_of_truncated_record_is_rejected() {
        // Valid header + a key-length prefix claiming 4 bytes but only 2 present.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(PREFS_MAGIC);
        bytes.push(PREFS_VERSION);
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(b"ke"); // truncated key
        assert_eq!(decode(&bytes), Err(PreferencesError::Corrupt));
    }
}

#[cfg(test)]
mod pending_write_regressions {
    use super::*;
    #[test]
    fn failed_key_is_retried_without_losing_another_handles_commit() {
        let app = format!("openapp-pending-regression-{}", std::process::id());
        let mut first = Preferences::reset(&app);
        first.set_str("first", "old");
        first.map.insert("first".into(), b"accepted".to_vec());
        first.pending.insert("first".into(), b"accepted".to_vec());
        first.persist_pending(|_, _| {
            Err(openapp_platform::PlatformError::FileSystem {
                operation: "write_file",
                message: "injected transient failure".into(),
            })
        });
        assert_eq!(first.get_str("first").as_deref(), Some("accepted"));
        let mut other = Preferences::load(&app).unwrap();
        other.set_str("peer", "independent");
        first.set_str("second", "new");
        let disk = Preferences::load(&app).unwrap();
        assert_eq!(disk.get_str("first").as_deref(), Some("accepted"));
        assert_eq!(disk.get_str("peer").as_deref(), Some("independent"));
        assert_eq!(disk.get_str("second").as_deref(), Some("new"));
        assert!(first.pending.is_empty());
        let _ = std::fs::remove_dir_all(app_data_dir(&app).unwrap());
    }
}

#[cfg(test)]
mod corruption_regressions {
    use super::*;

    #[test]
    fn truncated_suffix_duplicate_keys_and_invalid_utf8_reject_whole_store() {
        let valid = encode(&BTreeMap::from([("saved".into(), b"value".to_vec())]));
        // A complete prefix must never make an incomplete following record acceptable.
        let second = encode(&BTreeMap::from([("other".into(), b"contents".to_vec())]));
        for end in 6..second.len() {
            let mut bytes = valid.clone();
            bytes.extend_from_slice(&second[5..end]);
            assert_eq!(decode(&bytes), Err(PreferencesError::Corrupt), "end={end}");
        }
        let mut duplicate = valid.clone();
        duplicate.extend_from_slice(&valid[5..]);
        assert_eq!(decode(&duplicate), Err(PreferencesError::Corrupt));
        let mut invalid = valid;
        invalid[9] = 0xff;
        assert_eq!(decode(&invalid), Err(PreferencesError::Corrupt));
    }

    #[test]
    fn corrupt_file_survives_load_and_writes_from_existing_handle() {
        let app = format!("openapp-corrupt-store-{}", std::process::id());
        let mut store = Preferences::reset(&app);
        let path = prefs_path(&app).unwrap();
        let mut truncated = encode(&BTreeMap::from([("saved".into(), b"value".to_vec())]));
        truncated.push(1);
        for bytes in [b"foreign".to_vec(), vec![], truncated, b"OAKV\x09".to_vec()] {
            std::fs::write(&path, &bytes).unwrap();
            assert!(Preferences::load(&app).is_err());
            assert!(store
                .try_set_bytes_checked("workspace", b"new", |_| Ok(()))
                .is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert!(store.try_set_bytes("workspace", b"new").is_err());
            let pending = store.has_pending_writes();
            assert!(pending, "a refused write stays pending for the retry");
            assert!(store.try_flush().is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn missing_file_is_empty_but_unreadable_path_is_an_error() {
        let app = format!("openapp-unreadable-store-{}", std::process::id());
        let path = prefs_path(&app).unwrap();
        assert!(Preferences::load(&app).unwrap().map.is_empty());
        std::fs::create_dir_all(&path).unwrap();
        assert!(matches!(
            Preferences::load(&app),
            Err(PreferencesError::Unavailable(_))
        ));
        std::fs::remove_dir(path).unwrap();
    }
}
