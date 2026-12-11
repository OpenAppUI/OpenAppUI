//! Versioned restoration of an application-owned workspace model.
use crate::{persist_with, PersistError, PersistErrorKind, PersistenceBinding, Signal};
use openapp_platform_services::{Preferences, PreferencesError};
use std::rc::Rc;

/// Why a workspace could not be restored or saved; see [`WorkspaceError::kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkspaceErrorKind {
    /// The preference store could not be read, or a save did not reach the disk.
    Storage,
    /// The stored bytes are not a workspace envelope.
    Malformed,
    /// The stored workspace was written by a newer schema version than the codec supports.
    NewerVersion,
    /// The codec could not decode a supported version.
    Decode,
    /// The codec could not encode the live model.
    Encode,
    /// Another writer replaced the stored workspace with one this app refuses to overwrite.
    Conflict,
    /// The workspace's owner was retired; nothing more is saved.
    Retired,
}
/// Why a workspace could not be restored or saved. [`kind`](Self::kind) says
/// why; [`Display`](std::fmt::Display) gives the cause as text. Returned by
/// [`WorkspaceState::restore`], [`WorkspaceState::flush`] and the closures of a
/// [`WorkspaceCodec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceError {
    kind: WorkspaceErrorKind,
    message: String,
}
impl WorkspaceError {
    /// An error of `kind` carrying `message`: the door an application's codec
    /// reports its failure through (usually [`WorkspaceErrorKind::Decode`] or
    /// [`WorkspaceErrorKind::Encode`]).
    pub fn new(kind: WorkspaceErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    /// Why the workspace could not be restored or saved.
    pub const fn kind(&self) -> WorkspaceErrorKind {
        self.kind
    }
    /// The cause, as text.
    pub fn message(&self) -> &str {
        &self.message
    }
}
impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for WorkspaceError {}
impl From<PersistError> for WorkspaceError {
    fn from(e: PersistError) -> Self {
        let kind = match e.kind() {
            PersistErrorKind::Retired => WorkspaceErrorKind::Retired,
            PersistErrorKind::Encode => WorkspaceErrorKind::Encode,
            PersistErrorKind::Conflict => WorkspaceErrorKind::Conflict,
            PersistErrorKind::Storage | PersistErrorKind::Rejected => WorkspaceErrorKind::Storage,
        };
        Self::new(kind, e.message())
    }
}

/// Application codec and repair policy. Decode migrates any supported older version.
pub struct WorkspaceCodec<T> {
    version: u32,
    #[allow(clippy::type_complexity)]
    encode: Rc<dyn Fn(&T) -> Result<Vec<u8>, WorkspaceError>>,
    #[allow(clippy::type_complexity)]
    decode: Rc<dyn Fn(u32, &[u8]) -> Result<T, WorkspaceError>>,
    #[allow(clippy::type_complexity)]
    repair: Rc<dyn Fn(&mut T) -> Vec<String>>,
}
impl<T> WorkspaceCodec<T> {
    /// Create a codec. Unknown future versions are rejected before decode or writes.
    pub fn new(
        version: u32,
        encode: impl Fn(&T) -> Result<Vec<u8>, WorkspaceError> + 'static,
        decode: impl Fn(u32, &[u8]) -> Result<T, WorkspaceError> + 'static,
    ) -> Self {
        Self {
            version,
            encode: Rc::new(encode),
            decode: Rc::new(decode),
            repair: Rc::new(|_| vec![]),
        }
    }
    /// Repair catalog/layout differences and return user-facing diagnostics.
    pub fn repair(mut self, repair: impl Fn(&mut T) -> Vec<String> + 'static) -> Self {
        self.repair = Rc::new(repair);
        self
    }
}
/// Evidence of the one startup restore; hot reload must retain the workspace owner.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorkspaceRestore {
    /// Stored application version, absent for a new workspace.
    pub previous_version: Option<u32>,
    /// Whether the application's decoder migrated an older schema.
    pub migrated: bool,
    /// Repairs applied before publishing the live model.
    pub repairs: Vec<String>,
}
/// One live workspace value, saved on a debounce, on window close and quit,
/// and by an explicit, fallible [`Self::flush`].
/// Widgets bind projections of `model`; persistence never creates a second editable model.
/// Store plain values and stable IDs in this model. Runtime objects restored from
/// snapshots have independent state unless bound back to this model. For docks,
/// build one writable binding over the model and project the layout field out
/// of it, so structural and tab edits stay in this model:
///
/// ```ignore
/// let workspace = Rc::new(WorkspaceState::restore(app_id, "workspace", defaults, codec)?);
/// let model = SignalBinding::with_writer(workspace.model_signal(), {
///     let workspace = workspace.clone();
///     move |value| {
///         workspace.set_model(value);
///         true
///     }
/// });
/// let snapshot = field!(model, layout);
/// dock_area(DockLayout::restore(&snapshot.peek())).layout_snapshot(snapshot)
/// ```
pub struct WorkspaceState<T: Clone + Send + 'static> {
    model: Signal<T>,
    persistence: PersistenceBinding,
    restore: WorkspaceRestore,
}
impl<T: Clone + Send + 'static> WorkspaceState<T> {
    /// Restore once before constructing views. Corrupt/future data is left untouched
    /// on error; choosing defaults/reset is an explicit application decision.
    ///
    /// `key` is the preferences key the workspace is stored under, as it is.
    /// To start over from `default` after a
    /// [`Malformed`](WorkspaceErrorKind::Malformed) or
    /// [`NewerVersion`](WorkspaceErrorKind::NewerVersion) error, remove that
    /// one key with [`Preferences::try_remove`](crate::Preferences::try_remove)
    /// and restore again; every other preference of the application is
    /// kept. [`Preferences::reset`](crate::Preferences::reset) empties the
    /// whole store instead, and is what a store that does not load at all
    /// needs.
    pub fn restore(
        app_id: impl Into<String>,
        key: impl Into<String>,
        default: T,
        codec: WorkspaceCodec<T>,
    ) -> Result<Self, WorkspaceError> {
        let app_id = app_id.into();
        let key = key.into();
        let prefs = Preferences::load(&app_id)
            .map_err(|e| WorkspaceError::new(WorkspaceErrorKind::Storage, e.to_string()))?;
        let (mut value, previous_version) = match prefs.get_bytes(&key) {
            None => (default, None),
            Some(bytes) => {
                let (Some(b"OAWS"), Some(version), Some(payload)) = (
                    bytes.get(..4),
                    bytes.get(4..8).and_then(|v| <[u8; 4]>::try_from(v).ok()),
                    bytes.get(8..),
                ) else {
                    return Err(WorkspaceError::new(
                        WorkspaceErrorKind::Malformed,
                        "malformed workspace envelope",
                    ));
                };
                let version = u32::from_le_bytes(version);
                if version > codec.version {
                    return Err(WorkspaceError::new(
                        WorkspaceErrorKind::NewerVersion,
                        format!(
                            "workspace version {version} is newer than supported {}",
                            codec.version
                        ),
                    ));
                }
                ((codec.decode)(version, payload)?, Some(version))
            }
        };
        let repairs = (codec.repair)(&mut value);
        let restore = WorkspaceRestore {
            previous_version,
            migrated: previous_version.is_some_and(|v| v < codec.version),
            repairs,
        };
        let model = Signal::new(value);
        let persistence = persist_with(model.read_only(), move |value| {
            let payload = (codec.encode)(&value)
                .map_err(|e| PersistError::new(PersistErrorKind::Encode, e.message()))?;
            let mut bytes = b"OAWS".to_vec();
            bytes.extend_from_slice(&codec.version.to_le_bytes());
            bytes.extend_from_slice(&payload);
            // Guard inside the existing Preferences merge/commit transaction.
            let mut prefs = Preferences::load(&app_id)
                .map_err(|e| PersistError::new(PersistErrorKind::Storage, e.to_string()))?;
            let rejected = |reason: &str| PreferencesError::Rejected(reason.to_owned());
            prefs
                .try_set_bytes_checked(&key, &bytes, |current| {
                    if let Some(current) = current {
                        let (Some(b"OAWS"), Some(version), Some(payload)) = (
                            current.get(..4),
                            current.get(4..8).and_then(|v| <[u8; 4]>::try_from(v).ok()),
                            current.get(8..),
                        ) else {
                            return Err(rejected("workspace changed to an unreadable format"));
                        };
                        let version = u32::from_le_bytes(version);
                        if version > codec.version {
                            return Err(rejected("workspace was replaced by a newer version"));
                        }
                        // A recognizable header does not prove the payload is readable.
                        // Refuse to overwrite a damaged replacement from another writer.
                        (codec.decode)(version, payload).map_err(|e| rejected(e.message()))?;
                    }
                    Ok(())
                })
                .map_err(|e| {
                    let kind = match e {
                        PreferencesError::Rejected(_) => PersistErrorKind::Conflict,
                        _ => PersistErrorKind::Storage,
                    };
                    PersistError::new(kind, e.to_string())
                })
        });
        Ok(Self {
            model,
            persistence,
            restore,
        })
    }
    /// The authoritative workspace model, read-only. Write it through
    /// [`Self::set_model`] / [`Self::update_model`]; to bind a control, build
    /// `SignalBinding::with_writer(state.model_signal(), ..)` over those
    /// writers and project its fields.
    pub fn model_signal(&self) -> openapp_signals::ReadSignal<T> {
        self.model.read_only()
    }
    /// Replace the workspace model; the change is persisted like any other.
    pub fn set_model(&self, value: T) {
        use openapp_signals::SignalSetFallback as _;
        self.model.set(value);
    }
    /// Edit the workspace model in place; the change is persisted like any other.
    pub fn update_model(&self, update: impl FnOnce(&mut T)) {
        self.model.update(update);
    }
    /// Startup migration/repair report.
    pub fn restoration(&self) -> &WorkspaceRestore {
        &self.restore
    }
    /// Existing debounced persistence binding, including failure observations.
    pub fn persistence(&self) -> &PersistenceBinding {
        &self.persistence
    }
    /// Write the latest model now. A change is also written when its debounce
    /// runs out and when a window closes or the app quits, so nothing is lost
    /// without this call; call it before approving shutdown when the app must
    /// see a write failure. Failures preserve the live model for retry.
    ///
    /// Every save first decodes the payload currently on disk and refuses to
    /// overwrite it when another writer replaced it with an unreadable, damaged
    /// or newer-version workspace. That refusal is sticky: once the app's own
    /// file is damaged, `flush` (and every debounced save) keeps failing until
    /// the application removes the stored workspace: its key alone with
    /// [`Preferences::try_remove`](crate::Preferences::try_remove) (the key
    /// given to [`Self::restore`]), or every preference with
    /// [`Preferences::reset`](crate::Preferences::reset). The next save then
    /// writes the live model.
    pub fn flush(&self) -> Result<(), WorkspaceError> {
        self.persistence.flush().map_err(WorkspaceError::from)
    }
}
