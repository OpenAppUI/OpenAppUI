//! Retained document workflows over the existing model, task, action and file APIs.
//! A Document owns a scope independently of its views. Clones share that owner.
use crate::{DocumentError, DocumentModel, DocumentPhase, DocumentSave, DocumentSession};
use openapp_platform_services::{
    DocumentRecovery, DocumentRecoveryId, DocumentRecoveryStore, DocumentStorage,
    DocumentWriteLease, DocumentWriteOutcome, RecentDocuments,
};
use openapp_signals::{ReadSignal, SignalScope};
use openapp_widget::{ProgressDelivery, ScopedTask, TaskScopeExt};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// Application file-format contract. Snapshot capture and encoding run on the UI
/// thread; disk IO runs on the installed blocking executor. Large codecs should
/// use persistent/pre-encoded snapshots to keep capture bounded. Decode constructs
/// a fresh model before it can replace any open document.
pub struct DocumentCodec<M: DocumentModel> {
    id: String,
    #[allow(clippy::type_complexity)]
    encode: Rc<dyn Fn(&M::Snapshot) -> Result<Vec<u8>, DocumentError>>,
    #[allow(clippy::type_complexity)]
    decode: Rc<dyn Fn(&[u8]) -> Result<M, DocumentError>>,
}
impl<M: DocumentModel> Clone for DocumentCodec<M> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            encode: self.encode.clone(),
            decode: self.decode.clone(),
        }
    }
}
impl<M: DocumentModel> DocumentCodec<M> {
    /// Stable codec identity must include its recovery format version.
    pub fn new(
        id: impl Into<String>,
        encode: impl Fn(&M::Snapshot) -> Result<Vec<u8>, DocumentError> + 'static,
        decode: impl Fn(&[u8]) -> Result<M, DocumentError> + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            encode: Rc::new(encode),
            decode: Rc::new(decode),
        }
    }
}
impl DocumentCodec<crate::TextDocument> {
    /// UTF-8 plaintext over a shared native `EditHistory<GapBuffer>`.
    pub fn utf8() -> Self {
        Self::new(
            "openapp/plaintext-utf8/v1",
            |s| Ok(s.as_bytes().to_vec()),
            |b| {
                let text = std::str::from_utf8(b).map_err(failed)?;
                let mut model = crate::GapBuffer::new();
                use crate::TextModel;
                model
                    .replace(crate::BytePos(0)..crate::BytePos(0), text)
                    .map_err(failed)?;
                crate::TextDocument::new(crate::SharedTextModel::new(crate::EditHistory::new(
                    model,
                )))
                .map_err(failed)
            },
        )
    }
}
/// Optional application-owned records shared by document sessions.
#[derive(Clone)]
#[non_exhaustive]
pub struct DocumentRecords {
    /// Preferences namespace for recent files. Recent-file updates load that
    /// store. A store that cannot be read or decoded costs only the
    /// recent-files update: the open or save succeeds and the document's
    /// state carries no error for it. The failure is what
    /// [`RecentDocuments::list`](crate::RecentDocuments::list) (and a
    /// workspace's [`records_signal`](DocumentWorkspace::records_signal))
    /// answers, until the application repairs the store:
    /// [`RecentDocuments::clear`](crate::RecentDocuments::clear) replaces the
    /// recent-files record alone,
    /// [`Preferences::reset`](crate::Preferences::reset) the whole store.
    /// Recovery envelopes live in files under `recovery` and do not depend
    /// on it.
    pub app_id: String,
    /// Recovery file location owner.
    pub recovery: DocumentRecoveryStore,
    /// Stable session identity; never derive it from an untrusted filename.
    pub recovery_id: DocumentRecoveryId,
    /// How many recent locations are kept; [`Self::DEFAULT_RECENT_CAPACITY`]
    /// unless the application chooses otherwise.
    pub recent_capacity: usize,
}
impl DocumentRecords {
    /// The recent-files capacity [`Self::new`] uses.
    pub const DEFAULT_RECENT_CAPACITY: usize = 20;
    /// Records with the default recent-files capacity.
    pub fn new(
        app_id: impl Into<String>,
        recovery: DocumentRecoveryStore,
        recovery_id: DocumentRecoveryId,
    ) -> Self {
        Self {
            app_id: app_id.into(),
            recovery,
            recovery_id,
            recent_capacity: Self::DEFAULT_RECENT_CAPACITY,
        }
    }
}
type DiskBaseline = Rc<RefCell<Option<(PathBuf, Arc<[u8]>)>>>;
/// A recovery write in progress: `None` without one, else whether the user asked
/// to save meanwhile. The save then follows the write, in the same operation.
type SaveAfterRecovery = Rc<Cell<Option<bool>>>;
type SaveDialog = Rc<RefCell<crate::FileDialog>>;
type Admission = Rc<RefCell<Option<Rc<dyn Fn(&Path) -> Result<(), DocumentError>>>>>;
/// Orders a document's recovery-file writes against its final deletion on the
/// blocking pool, where the work outlives the document's handles. A write
/// checks `closed` while holding `file`; the deletion [`Document::close`]
/// dispatches takes `file` after `closed` is set. So a write that already
/// started finishes before the deletion, and one that starts later writes
/// nothing.
#[derive(Default)]
struct RecoveryGate {
    closed: AtomicBool,
    file: Mutex<()>,
}
enum Operation<M: DocumentModel> {
    Save(DocumentSave<M>, bool),
    Choose(openapp_platform::FileDialog),
    Recover(M::Snapshot),
    DiscardRecovery,
}
struct Owner<M: DocumentModel> {
    id: DocumentId,
    session: DocumentSession<M>,
    task: ScopedTask<Operation<M>, (), (), DocumentError>,
    scope: SignalScope,
    records: Option<DocumentRecords>,
    admit: Admission,
    disk: DiskBaseline,
    recovery_gate: Arc<RecoveryGate>,
    save_dialog: SaveDialog,
    save_after_recovery: SaveAfterRecovery,
}
impl<M: DocumentModel> Drop for Owner<M> {
    fn drop(&mut self) {
        self.session.retire();
    }
}
/// One retained document and its serial operation scope. Dropping the final
/// handle retires delivery; a physical write still holds its destination lease.
///
/// A `Document` is a single-threaded handle: it is `Clone` and neither `Send`
/// nor `Sync`. A signal that carries documents (a list of open documents, the
/// active one) is therefore built with
/// [`Signal::new_shared_payload`](crate::Signal::new_shared_payload), the
/// constructor for values that stay on the thread that made them, as
/// [`DocumentWorkspace::documents_signal`] is. `Signal::new` asks for a `Send`
/// value and does not compile with a `Document` inside.
pub struct Document<M: DocumentModel>(Rc<Owner<M>>);
impl<M: DocumentModel> Clone for Document<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
struct Interrupted<M: DocumentModel> {
    session: DocumentSession<M>,
    armed: bool,
}
impl<M: DocumentModel> Drop for Interrupted<M> {
    fn drop(&mut self) {
        if self.armed {
            self.session.report_error(DocumentError::Failed(
                "document operation interrupted".into(),
            ));
        }
    }
}
impl<M: DocumentModel> Document<M> {
    /// Create a session over an existing settled model. Pass a location only for
    /// successfully loaded/saved content; use open() for file loading.
    pub fn new(
        model: M,
        location: Option<PathBuf>,
        codec: DocumentCodec<M>,
        storage: Arc<dyn DocumentStorage>,
        records: Option<DocumentRecords>,
    ) -> Self {
        let session = DocumentSession::new(model, location);
        let admit: Admission = Rc::new(RefCell::new(None));
        let worker_admit = admit.clone();
        let disk: DiskBaseline = Rc::new(RefCell::new(None));
        let worker_disk = disk.clone();
        let save_dialog = SaveDialog::default();
        let worker_dialog = save_dialog.clone();
        let save_after_recovery = SaveAfterRecovery::default();
        let worker_save = save_after_recovery.clone();
        let recovery_gate = Arc::new(RecoveryGate::default());
        let worker_gate = recovery_gate.clone();
        let scope = SignalScope::new();
        let session_for_task = session.clone();
        let worker_codec = codec.clone();
        let worker_storage = storage.clone();
        let worker_records = records.clone();
        let task = scope.task(
            ProgressDelivery::Latest,
            move |operation, _| {
                let session = session_for_task.clone();
                let codec = worker_codec.clone();
                let storage = worker_storage.clone();
                let records = worker_records.clone();
                let admit = worker_admit.clone();
                let disk = worker_disk.clone();
                let gate = worker_gate.clone();
                let dialog = worker_dialog.clone();
                let save_after = worker_save.clone();
                async move {
                    let mut guard = Interrupted {
                        session: session.clone(),
                        armed: true,
                    };
                    let result = execute(
                        operation, &session, &codec, storage, records, admit, disk, gate, dialog,
                        save_after,
                    )
                    .await;
                    if let Err(error) = &result {
                        session.report_error(error.clone());
                    }
                    guard.armed = false;
                    result
                }
            },
            |_: ()| {},
        );
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = DocumentId(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        Self(Rc::new(Owner {
            id,
            session,
            task,
            scope,
            records,
            admit,
            disk,
            recovery_gate,
            save_dialog,
            save_after_recovery,
        }))
    }
    /// Decode a new document without changing any existing session. A caller
    /// replacing a document must resolve its leave token before installing this.
    pub async fn open(
        path: PathBuf,
        codec: DocumentCodec<M>,
        storage: Arc<dyn DocumentStorage>,
        records: Option<DocumentRecords>,
    ) -> Result<Self, DocumentError> {
        let read = storage.clone();
        let location = path.clone();
        let bytes = openapp_async::unblock(move || read.read(&location))
            .await
            .map_err(failed)?;
        let model = (codec.decode)(&bytes)?;
        let (point, _) = model.capture()?;
        model.acknowledge(&point)?;
        let document = Self::new(model, Some(path.clone()), codec, storage, records.clone());
        document
            .0
            .disk
            .replace(Some((path.clone(), Arc::from(bytes))));
        if let Some(records) = records {
            // A recent-files store that cannot be updated costs only the
            // entry: the document opened, and its state stays free of an
            // error that would make a clean document ask at close.
            let _ = openapp_async::unblock(move || {
                RecentDocuments::new(records.app_id, records.recent_capacity).record(&path)
            })
            .await;
        }
        Ok(document)
    }
    /// Restore a recovered draft. Its original location is advisory: Save As is
    /// required so recovery cannot silently overwrite a changed original file.
    pub fn recover(
        record: DocumentRecovery,
        codec: DocumentCodec<M>,
        storage: Arc<dyn DocumentStorage>,
        records: Option<DocumentRecords>,
    ) -> Result<Self, DocumentError> {
        if record.codec != codec.id {
            return Err(DocumentError::Failed(
                "recovery codec/version mismatch".into(),
            ));
        }
        let model = (codec.decode)(&record.payload)?;
        model.mark_unsaved();
        Ok(Self::new(model, None, codec, storage, records))
    }
    /// This document's identity: the same for every handle of it, never
    /// shared with another document of the process. Key a list of editors by it.
    pub fn id(&self) -> DocumentId {
        self.0.id
    }
    /// Whether two handles refer to the same retained session.
    pub fn same_document(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    /// The sole editable model owner.
    pub fn model(&self) -> &M {
        self.0.session.model()
    }
    /// Pure session coordination, also useful for application-specific leave UI.
    pub fn session(&self) -> &DocumentSession<M> {
        &self.0.session
    }
    /// Observe phase/location/errors. All UI status derives from this and the model.
    pub fn state_signal(&self) -> ReadSignal<crate::DocumentState> {
        self.0.session.state_signal()
    }
    /// Tracked dirty state: whether the model holds changes its saved point
    /// does not. A new untitled document nobody edited is not dirty, and
    /// closing it asks nothing; having no location, its [`Self::save`] opens
    /// Save As. A recovered draft is dirty from the start.
    pub fn is_dirty(&self) -> bool {
        self.0.session.is_dirty()
    }
    fn submit(&self, operation: Operation<M>) -> Result<(), DocumentError> {
        if self.0.task.submit(operation) {
            Ok(())
        } else {
            self.0.session.report_error(DocumentError::Busy);
            Err(DocumentError::Busy)
        }
    }
    fn refusal(&self, error: DocumentError) -> DocumentError {
        if self.state_signal().peek().phase == DocumentPhase::Idle {
            self.0.session.report_error(error.clone());
        }
        error
    }
    fn admit(&self, path: &Path) -> Result<(), DocumentError> {
        if let Some(admit) = self.0.admit.borrow().as_ref() {
            admit(path).map_err(|e| self.refusal(e))?;
        }
        Ok(())
    }
    /// Save current content. An untitled document has no destination yet, so
    /// this opens Save As with the picker of [`Self::set_save_dialog`]. While a
    /// recovery snapshot is being written, which the user did not ask for and
    /// cannot see, the save is accepted and follows that write.
    pub fn save(&self) -> Result<(), DocumentError> {
        let state = self.state_signal().peek();
        let after_recovery =
            state.phase == DocumentPhase::Recovering && self.0.save_after_recovery.get().is_some();
        match state.location {
            location if after_recovery => {
                if let Some(location) = location {
                    self.admit(&location)?;
                }
                self.0.save_after_recovery.set(Some(true));
                Ok(())
            }
            None => self.save_as(self.save_dialog()),
            Some(location) => {
                self.admit(&location)?;
                let request = self
                    .0
                    .session
                    .begin_save(None)
                    .map_err(|e| self.refusal(e))?;
                self.submit(Operation::Save(request, false))
            }
        }
    }
    /// Explicitly authorize replacing an externally changed file on the next save.
    /// Only this operation bypasses the optimistic disk check. A failure keeps
    /// the original baseline, so a subsequent ordinary save still detects it.
    /// This does not promise cross-process compare-and-swap.
    pub fn overwrite_external_changes(&self) -> Result<(), DocumentError> {
        if self.state_signal().peek().phase != DocumentPhase::Idle {
            return Err(DocumentError::Busy);
        }
        let location = self
            .state_signal()
            .peek()
            .location
            .ok_or(DocumentError::NoLocation)?;
        self.admit(&location)?;
        let request = self
            .0
            .session
            .begin_save(Some(location))
            .map_err(|e| self.refusal(e))?;
        self.submit(Operation::Save(request, true))
    }
    /// Explicit destination, useful for application pickers and deterministic tests.
    pub fn save_to(&self, path: PathBuf) -> Result<(), DocumentError> {
        self.admit(&path)?;
        let request = self
            .0
            .session
            .begin_save(Some(path))
            .map_err(|e| self.refusal(e))?;
        self.submit(Operation::Save(request, false))
    }
    /// Run an existing native picker. Cancellation keeps path and baseline intact.
    pub fn save_as(&self, picker: crate::FileDialog) -> Result<(), DocumentError> {
        self.0.session.begin_choose().map_err(|e| self.refusal(e))?;
        self.submit(Operation::Choose(picker))
    }
    /// The Save As picker this document opens on its own: for [`Self::save`]
    /// of an untitled document and for the Save As action of
    /// [`Self::actions`]. Give it the application's file-type filters, a
    /// default name, a title or a parent window; the default is a bare
    /// `FileDialog::new()`. [`Self::save_as`] takes its picker as an argument
    /// and does not read this one.
    pub fn set_save_dialog(&self, picker: crate::FileDialog) {
        self.0.save_dialog.replace(picker);
    }
    fn save_dialog(&self) -> crate::FileDialog {
        self.0.save_dialog.borrow().clone()
    }
    /// Write a recovery snapshot without cleaning the document. Refused with
    /// [`DocumentError::Retired`] after [`Self::close`].
    pub fn write_recovery(&self) -> Result<(), DocumentError> {
        self.recover_with(DocumentSession::begin_recovery)
    }
    fn recover_with(
        &self,
        begin: fn(&DocumentSession<M>) -> Result<M::Snapshot, DocumentError>,
    ) -> Result<(), DocumentError> {
        if self.0.records.is_none() {
            return Err(DocumentError::Failed("recovery is not configured".into()));
        }
        if self.0.recovery_gate.closed.load(Ordering::SeqCst) {
            return Err(DocumentError::Retired);
        }
        let snapshot = begin(&self.0.session)?;
        self.0.save_after_recovery.set(Some(false));
        self.submit(Operation::Recover(snapshot))
    }
    /// Periodic dirty recovery. The returned existing timer handle controls
    /// lifetime; no new timer/runtime subsystem is introduced. A failed save stays
    /// in [`Self::state_signal`] while recovery goes on in the background.
    pub fn auto_recovery(&self, period: std::time::Duration) -> crate::IntervalHandle {
        let weak = Rc::downgrade(&self.0);
        // The snapshots belong to the document. The window that opened it can
        // close or be minimized while another one edits it.
        self.0.scope.run(|| {
            openapp_widget::__private::app_interval(period, move || {
                if let Some(owner) = weak.upgrade() {
                    let doc = Document(owner);
                    if doc.is_dirty() && doc.state_signal().peek().phase == DocumentPhase::Idle {
                        let _ = doc.recover_with(DocumentSession::begin_background_recovery);
                    }
                }
            })
        })
    }
    /// Delete recovery after an explicit discard decision, as one of this
    /// document's serial operations: refused while another is in progress,
    /// and reported through [`Self::state_signal`] like a save. Admission
    /// prevents a cleanup racing a newer recovery write in this session.
    ///
    /// The deletion belongs to the document's scope. It has happened once the
    /// phase is back to `Idle`; dropping the last handle before that cancels
    /// it and leaves the recovery file. The document stays open and a later
    /// recovery write puts the file back. To end a document, call
    /// [`Self::close`] (or [`DocumentWorkspace::close`]), which needs no
    /// waiting.
    pub fn discard_recovery(&self) -> Result<(), DocumentError> {
        let _ = self.0.session.begin_recovery()?;
        self.0.save_after_recovery.set(None);
        self.submit(Operation::DiscardRecovery)
    }
    /// End this document's recovery: delete its recovery file and write no
    /// further one. Call it when the document is closed for good, after the
    /// leave decision (saved, or the user chose to discard). It never
    /// refuses and never waits: the deletion is ordered after a recovery
    /// write already in progress and completes even if every handle is
    /// dropped right after this call. Without recovery records it does
    /// nothing.
    ///
    /// The model and the other operations stay usable through handles that
    /// remain; only recovery is over ([`Self::write_recovery`] answers
    /// [`DocumentError::Retired`]). A deletion that fails leaves the file,
    /// which the next listing offers as a recoverable draft.
    pub fn close(&self) {
        drop(self.end_recovery());
    }
    /// [`Self::close`], answering the deletion already dispatched to the
    /// blocking pool (`None` without recovery records).
    pub(crate) fn end_recovery(
        &self,
    ) -> Option<impl std::future::Future<Output = Result<(), crate::DocumentIoError>> + use<M>>
    {
        let gate = self.0.recovery_gate.clone();
        gate.closed.store(true, Ordering::SeqCst);
        let records = self.0.records.clone()?;
        Some(openapp_async::unblock(move || {
            let _writes_done = gate.file.lock().unwrap_or_else(|e| e.into_inner());
            records.recovery.discard(&records.recovery_id)
        }))
    }
    /// Create scope-owned action adapters using the existing action registry.
    /// Call inside the receiving view/window scope; metadata and gates stay shared.
    /// The titles come from the bundled catalogs (`document-action-save`,
    /// `document-action-save-as`) and follow the active language.
    /// Called outside a live scope, both handles are inert (`scoped_action_or_inert`).
    pub fn actions(&self, id_prefix: &str) -> DocumentActions {
        let doc = self.clone();
        let enabled_doc = self.clone();
        let save = crate::scoped_action_or_inert(
            crate::ActionDef::new(
                format!("{id_prefix}.save"),
                crate::MaybeSignal::computed(|| word("document-action-save", "Save")),
            )
            .enabled_when(crate::derived(move || {
                matches!(
                    enabled_doc.state_signal().get().phase,
                    DocumentPhase::Idle | DocumentPhase::Recovering
                )
            })),
            move || {
                let _ = doc.save();
            },
        );
        let doc = self.clone();
        let enabled_doc = self.clone();
        let save_as = crate::scoped_action_or_inert(
            crate::ActionDef::new(
                format!("{id_prefix}.save-as"),
                crate::MaybeSignal::computed(|| word("document-action-save-as", "Save As…")),
            )
            .enabled_when(crate::derived(move || {
                enabled_doc.state_signal().get().phase == DocumentPhase::Idle
            })),
            move || {
                let _ = doc.save_as(doc.save_dialog());
            },
        );
        DocumentActions { save, save_as }
    }
}
/// A retained [`Document`]'s process-unique identity, from [`Document::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocumentId(u64);
impl DocumentId {
    /// The identity as a number, e.g. for an action id or an accessibility label.
    pub fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for DocumentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
/// Shared action metadata/activation for menus, buttons and command palettes.
#[non_exhaustive]
pub struct DocumentActions {
    /// Save. Bind a keyboard shortcut once at the application active-document level.
    pub save: crate::ActionHandle,
    /// Save As, with the same session admission gate.
    pub save_as: crate::ActionHandle,
}
async fn write(
    storage: Arc<dyn DocumentStorage>,
    path: PathBuf,
    bytes: Arc<[u8]>,
    expected: Option<Arc<[u8]>>,
    gate: Option<Arc<RecoveryGate>>,
) -> Result<DocumentWriteOutcome, DocumentError> {
    openapp_async::unblock(move || {
        let _open = match &gate {
            Some(gate) => {
                let held = gate.file.lock().unwrap_or_else(|e| e.into_inner());
                if gate.closed.load(Ordering::SeqCst) {
                    return Err(DocumentError::Retired);
                }
                Some(held)
            }
            None => None,
        };
        let lease = DocumentWriteLease::acquire(&path).map_err(failed)?;
        if let Some(expected) = expected {
            if storage
                .read(lease.path())
                .map_or(true, |current| current.as_slice() != expected.as_ref())
            {
                return Err(DocumentError::ExternalChange);
            }
        }
        storage.write(lease.path(), &bytes).map_err(failed)
        // Lease remains in this worker even if the awaiting future is dropped.
    })
    .await
}
/// Ask for a destination and capture the save to it; `None` when the user cancels.
async fn choose<M: DocumentModel>(
    picker: crate::FileDialog,
    session: &DocumentSession<M>,
    admit: &Admission,
) -> Result<Option<DocumentSave<M>>, DocumentError> {
    let path = picker.save_file_async().await;
    session.finish_choose()?;
    let Some(path) = path else {
        return Ok(None);
    };
    if let Some(admit) = admit.borrow().as_ref() {
        admit(&path)?;
    }
    session.begin_save(Some(path)).map(Some)
}
#[allow(clippy::too_many_arguments)]
async fn execute<M: DocumentModel>(
    operation: Operation<M>,
    session: &DocumentSession<M>,
    codec: &DocumentCodec<M>,
    storage: Arc<dyn DocumentStorage>,
    records: Option<DocumentRecords>,
    admit: Admission,
    disk: DiskBaseline,
    gate: Arc<RecoveryGate>,
    save_dialog: SaveDialog,
    save_after_recovery: SaveAfterRecovery,
) -> Result<(), DocumentError> {
    let (request, overwrite) = match operation {
        Operation::Choose(picker) => match choose(picker, session, &admit).await? {
            Some(request) => (request, false),
            None => return Ok(()),
        },
        Operation::Save(request, overwrite) => (request, overwrite),
        Operation::Recover(snapshot) => {
            let result = async {
                let storage = storage.clone();
                let records = records
                    .clone()
                    .ok_or_else(|| DocumentError::Failed("recovery is not configured".into()))?;
                let payload = (codec.encode)(&snapshot)?;
                let bytes = DocumentRecovery::new(
                    codec.id.clone(),
                    session.state_signal().peek().location,
                    payload,
                )
                .to_bytes()
                .map_err(failed)?;
                let path = records.recovery.path(&records.recovery_id);
                match write(storage, path, Arc::from(bytes), None, Some(gate)).await? {
                    DocumentWriteOutcome::Durable => Ok(()),
                    DocumentWriteOutcome::CommittedNotSynced(e) => Err(DocumentError::Failed(
                        format!("recovery committed but directory sync failed: {e}"),
                    )),
                }
            }
            .await;
            session.finish_recovery(result.clone());
            if save_after_recovery.take() != Some(true) {
                return result;
            }
            if session.state_signal().peek().location.is_some() {
                (session.begin_save(None)?, false)
            } else {
                session.begin_choose()?;
                let picker = save_dialog.borrow().clone();
                match choose(picker, session, &admit).await? {
                    Some(request) => (request, false),
                    None => return Ok(()),
                }
            }
        }
        Operation::DiscardRecovery => {
            let result = if let Some(records) = records {
                openapp_async::unblock(move || records.recovery.discard(&records.recovery_id))
                    .await
                    .map_err(failed)
            } else {
                Ok(())
            };
            session.finish_recovery(result.clone());
            return result;
        }
    };
    let bytes = match (codec.encode)(request.snapshot()) {
        Ok(bytes) => bytes,
        Err(error) => {
            session.finish_save(&request, Err(error.clone()))?;
            return Err(error);
        }
    };
    let bytes: Arc<[u8]> = Arc::from(bytes);
    let expected = disk
        .borrow()
        .as_ref()
        .filter(|(path, _)| {
            !overwrite && workspace::normalize(path) == workspace::normalize(request.location())
        })
        .map(|(_, bytes)| bytes.clone());
    let outcome = write(
        storage,
        request.location().to_path_buf(),
        bytes.clone(),
        expected,
        None,
    )
    .await;
    match outcome {
        Err(error) => {
            session.finish_save(&request, Err(error.clone()))?;
            Err(error)
        }
        Ok(outcome) => {
            disk.replace(Some((request.location().to_path_buf(), bytes)));

            // Cleanup is serialized after this save and only when no newer edits
            // exist; it never removes recovery for newer unsaved content.
            if let Some(records) = records {
                let location = request.location().to_path_buf();
                let clean = session.matches_save(&request);
                let cleanup = openapp_async::unblock(move || {
                    // The two records are independent: a recent-files store
                    // that cannot be updated costs only its entry, and never
                    // keeps a saved document's recovery file.
                    let _ = RecentDocuments::new(records.app_id, records.recent_capacity)
                        .record(&location);
                    if clean {
                        records.recovery.discard(&records.recovery_id)?;
                    }
                    Ok::<(), crate::DocumentIoError>(())
                })
                .await;
                if let Err(e) = cleanup {
                    session.finish_save(&request, Ok(()))?;
                    return Err(DocumentError::Failed(format!(
                        "document saved; its recovery file was not removed: {e}"
                    )));
                }
            }
            session.finish_save(&request, Ok(()))?;
            match outcome {
                DocumentWriteOutcome::Durable => Ok(()),
                DocumentWriteOutcome::CommittedNotSynced(e) => Err(DocumentError::Failed(format!(
                    "document replaced; directory sync failed: {e}"
                ))),
            }
        }
    }
}

/// A storage or record failure as the document workflow's error: its text.
pub(crate) fn failed(error: impl std::fmt::Display) -> DocumentError {
    DocumentError::Failed(error.to_string())
}
/// A document-workflow string from the bundled catalogs, in the active
/// language (the lookup reads the live strings locale, so a reactive reader
/// follows a switch). A translator that does not carry the key (an
/// application translator installed without the bundled catalogs) answers the
/// English source text, never the key.
pub(crate) fn word(key: &str, english: &str) -> String {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let text = openapp_i18n::translate(key, &openapp_i18n::TranslationArgs::new());
    if text.is_empty() || text == key {
        english.to_owned()
    } else {
        text.into_owned()
    }
}
mod close;
pub use close::{
    DocumentCloseCoordinator, DocumentCloseItem, DocumentClosePrompt, DocumentCloseTarget,
    DocumentView,
};

mod workspace;
pub use workspace::{
    DocumentClosePolicies, DocumentOpenRequest, DocumentRecord, DocumentWorkspace,
};
mod presentation;
pub use presentation::{document_close_dialog, DocumentCloseLabels};
