//! Application-owned document catalog; repeated opens alias the same owner.
//!
//! A workspace keeps every document it created, opened or recovered: each one
//! is registered with the workspace's close coordinator (so close and quit ask
//! about it) and, when recovery is configured, writes periodic recovery
//! snapshots, until [`DocumentWorkspace::close`] (the document is done) or
//! [`DocumentWorkspace::release`] (the application takes it over).
//!
//! Every document is registered in one window, [`WindowId::MAIN`] unless
//! [`DocumentWorkspace::with_window`] names another. An application that
//! shows documents in several windows moves each one to the window that shows
//! it with [`DocumentWorkspace::move_to_window`], so closing a window asks
//! about that window's documents only.
use super::*;
use crate::{ClosePolicy, QuitPolicy, WindowId};
use openapp_platform_services::{DocumentIoError, DocumentRecoveryId};
use openapp_signals::Signal;
use openapp_widget::{Loadable, ScopedResource, TaskState};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    time::Duration,
};
/// What a workspace keeps alive for one retained document.
struct Kept {
    _view: DocumentView,
    _recovery: Option<crate::IntervalHandle>,
}
struct Catalog<M: DocumentModel> {
    codec: DocumentCodec<M>,
    storage: Arc<dyn DocumentStorage>,
    app_id: Option<String>,
    documents: Signal<Vec<Document<M>>>,
    kept: RefCell<HashMap<DocumentId, Kept>>,
    close: DocumentCloseCoordinator,
    window: Cell<WindowId>,
    auto_recovery: Cell<Option<Duration>>,
    recent_capacity: Cell<usize>,
    open_dialog: RefCell<crate::FileDialog>,
    save_dialog: RefCell<Option<crate::FileDialog>>,
    scope: SignalScope,
    opening: OnceCell<ScopedTask<DocumentOpenRequest, (), (), DocumentError>>,
    records: OnceCell<ScopedResource<Vec<DocumentRecord>, DocumentIoError>>,
}
/// Retain document sessions independently of mounted tabs and deduplicate open
/// locations. Save As refuses destinations already owned/reserved in this catalog.
///
/// The common case is one call: [`Self::native`] gives native file storage,
/// recent files, recovery records and periodic recovery snapshots. Open the
/// app's documents with [`Self::open_picker`], [`Self::open_path`],
/// [`Self::open_paths`], [`Self::open_record`]; present
/// [`Self::documents_signal`] and [`Self::records_signal`]; install
/// [`Self::close_policies`]; end a document with [`Self::close`].
pub struct DocumentWorkspace<M: DocumentModel>(Rc<Catalog<M>>);
impl<M: DocumentModel> Clone for DocumentWorkspace<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
/// One entry of a workspace's [`records_signal`](DocumentWorkspace::records_signal):
/// a document the app can offer to open again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentRecord {
    /// A recently opened or saved file, newest first.
    Recent(PathBuf),
    /// Unsaved work from an earlier session, recoverable as an untitled draft.
    Recoverable {
        /// The recovery identity; pass it to [`DocumentWorkspace::open_recovery`].
        id: DocumentRecoveryId,
        /// The file the draft was edited from, if it had one. Recovery never
        /// writes it.
        location: Option<PathBuf>,
    },
    /// A recovery file the workspace cannot offer as a draft; it is kept,
    /// never deleted by the workspace. No recovery identity names it (the
    /// file may not be named by one), so
    /// [`DocumentRecoveryStore::discard`](crate::DocumentRecoveryStore::discard)
    /// does not apply: an application that lets the user dismiss the entry
    /// passes `path` to
    /// [`DocumentRecoveryStore::discard_file`](crate::DocumentRecoveryStore::discard_file).
    Unreadable {
        /// The recovery file.
        path: PathBuf,
        /// Why it is not offered: the read or decode failure of the file's
        /// contents, or
        /// [`InvalidIdentity`](crate::DocumentIoErrorKind::InvalidIdentity)
        /// for a file that decodes but whose name is not a recovery identity.
        error: DocumentIoError,
    },
}
impl DocumentRecord {
    /// The open request this record names — a recent file's path or a
    /// draft's recovery — or `None` for an unreadable recovery file. A row
    /// button opens it with `button(..).submits(&workspace, request)`.
    pub fn open_request(&self) -> Option<DocumentOpenRequest> {
        match self {
            Self::Recent(path) => Some(DocumentOpenRequest::Path(path.clone())),
            Self::Recoverable { id, .. } => Some(DocumentOpenRequest::Recovery(id.clone())),
            Self::Unreadable { .. } => None,
        }
    }
}
/// A request the workspace's open operation serves, one at a time. A group
/// of files that arrives together is one request: [`Self::Paths`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentOpenRequest {
    /// Ask the user with the native open picker.
    Picker,
    /// Open this file.
    Path(PathBuf),
    /// Open these files, in order. A file that fails does not stop the ones
    /// after it; the request then fails with the first error.
    Paths(Vec<PathBuf>),
    /// Recover this earlier session's draft.
    Recovery(DocumentRecoveryId),
}
/// The window close policy and the application quit policy of one
/// [`DocumentCloseCoordinator`], from a single call: install `window` on each
/// document window ([`WindowConfig::close_policy`](crate::WindowConfig::close_policy))
/// and `app` on the application ([`WidgetApp::quit_policy`](crate::WidgetApp::quit_policy)).
#[derive(Clone)]
#[non_exhaustive]
pub struct DocumentClosePolicies {
    /// Asks before a window with unsaved documents closes.
    pub window: ClosePolicy,
    /// Asks before the application quits with unsaved documents.
    pub app: QuitPolicy,
}
pub(super) fn normalize(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        parent
            .canonicalize()
            .unwrap_or_else(|_| parent.to_path_buf())
            .join(path.file_name().unwrap_or_default())
    })
}
impl<M: DocumentModel> DocumentWorkspace<M> {
    /// The period [`Self::native`] writes recovery snapshots of dirty documents at.
    pub const DEFAULT_AUTO_RECOVERY: Duration = Duration::from_secs(10);
    /// A catalog uses one codec/storage capability and optional app-data
    /// records. No periodic recovery: see [`Self::with_auto_recovery`].
    pub fn new(
        codec: DocumentCodec<M>,
        storage: Arc<dyn DocumentStorage>,
        app_id: Option<String>,
    ) -> Self {
        Self(Rc::new(Catalog {
            codec,
            storage,
            app_id,
            documents: Signal::new_shared_payload(Vec::new()),
            kept: RefCell::new(HashMap::new()),
            close: DocumentCloseCoordinator::new(),
            window: Cell::new(WindowId::MAIN),
            auto_recovery: Cell::new(None),
            recent_capacity: Cell::new(DocumentRecords::DEFAULT_RECENT_CAPACITY),
            open_dialog: RefCell::new(crate::FileDialog::new()),
            save_dialog: RefCell::new(None),
            scope: SignalScope::new(),
            opening: OnceCell::new(),
            records: OnceCell::new(),
        }))
    }
    /// The common native workspace: native file storage, recent files and
    /// recovery records under `app_id`, and recovery snapshots of dirty
    /// documents every [`Self::DEFAULT_AUTO_RECOVERY`].
    pub fn native(app_id: impl Into<String>, codec: DocumentCodec<M>) -> Self {
        let workspace = Self::new(
            codec,
            Arc::new(openapp_platform_services::NativeDocumentStorage),
            Some(app_id.into()),
        );
        workspace
            .0
            .auto_recovery
            .set(Some(Self::DEFAULT_AUTO_RECOVERY));
        workspace
    }
    /// Write recovery snapshots of dirty documents every `period` (`None`:
    /// never automatically). Applies to documents retained afterwards; needs
    /// an app id for its recovery records.
    #[must_use]
    pub fn with_auto_recovery(self, period: Option<Duration>) -> Self {
        self.0.auto_recovery.set(period);
        self
    }
    /// The one window the workspace registers every document in for close
    /// confirmation (default [`WindowId::MAIN`]). Applies to documents
    /// retained afterwards. Closing that window asks about all of them;
    /// closing any other window asks about none. An application with one
    /// document per window moves each document to its window with
    /// [`Self::move_to_window`]; one showing a document in several windows at
    /// once registers the further views with [`Self::close_coordinator`].
    #[must_use]
    pub fn with_window(self, window: WindowId) -> Self {
        self.0.window.set(window);
        self
    }
    /// How many recent files the workspace keeps and lists (default
    /// [`DocumentRecords::DEFAULT_RECENT_CAPACITY`], at most 100). Applies to
    /// documents retained afterwards and to the next listing.
    #[must_use]
    pub fn with_recent_capacity(self, capacity: usize) -> Self {
        self.0.recent_capacity.set(capacity);
        self
    }
    /// The native open picker of [`Self::open_picker`]: give it the
    /// application's file-type filters, a title or a parent window. The
    /// default is a bare `FileDialog::new()`.
    #[must_use]
    pub fn with_open_dialog(self, picker: crate::FileDialog) -> Self {
        self.0.open_dialog.replace(picker);
        self
    }
    /// The Save As picker of every document retained afterwards
    /// ([`Document::set_save_dialog`]): what Save shows for an untitled
    /// document and what the Save As action shows.
    #[must_use]
    pub fn with_save_dialog(self, picker: crate::FileDialog) -> Self {
        self.0.save_dialog.replace(Some(picker));
        self
    }
    /// Register `document` in `window` instead of the window it is in, so
    /// closing `window` asks about it and closing its former window no longer
    /// does. `false` for a document this workspace does not retain.
    pub fn move_to_window(&self, document: &Document<M>, window: WindowId) -> bool {
        let mut kept = self.0.kept.borrow_mut();
        let Some(entry) = kept.get_mut(&document.id()) else {
            return false;
        };
        // The new registration exists before the old one ends: a decision
        // pending on the document is asked again, never dropped.
        let view = self.0.close.attach(window, document);
        let former = std::mem::replace(&mut entry._view, view);
        drop(kept);
        drop(former);
        true
    }
    /// The coordinator every retained document is registered with; its
    /// [`prompt`](DocumentCloseCoordinator::prompt) drives
    /// [`document_close_dialog`](crate::document_close_dialog).
    pub fn close_coordinator(&self) -> DocumentCloseCoordinator {
        self.0.close.clone()
    }
    /// The window close policy and the application quit policy, in one call.
    pub fn close_policies(&self) -> DocumentClosePolicies {
        self.0.close.policies()
    }
    fn records(&self) -> Result<Option<DocumentRecords>, DocumentError> {
        let Some(app_id) = &self.0.app_id else {
            return Ok(None);
        };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| DocumentError::Failed(e.to_string()))?
            .as_nanos();
        let id = DocumentRecoveryId::new(format!("{}-{now}-{n}", std::process::id()))
            .map_err(super::failed)?;
        let mut records = DocumentRecords::new(
            app_id.clone(),
            DocumentRecoveryStore::for_app(app_id).map_err(super::failed)?,
            id,
        );
        records.recent_capacity = self.0.recent_capacity.get();
        Ok(Some(records))
    }
    fn retain(&self, document: Document<M>) -> Document<M> {
        let weak = Rc::downgrade(&self.0);
        let this = std::rc::Rc::downgrade(&document.0);
        *document.0.admit.borrow_mut() = Some(Rc::new(move |path: &Path| {
            let Some(catalog) = weak.upgrade() else {
                return Ok(());
            };
            let path = normalize(path);
            if catalog.documents.peek().iter().any(|other| {
                if this.ptr_eq(&Rc::downgrade(&other.0)) {
                    return false;
                }
                let state = other.state_signal().peek();
                state
                    .location
                    .as_deref()
                    .into_iter()
                    .chain(state.destination.as_deref())
                    .any(|p| normalize(p) == path)
            }) {
                Err(DocumentError::Failed(
                    "destination already belongs to another open document".into(),
                ))
            } else {
                Ok(())
            }
        }));
        if let Some(picker) = self.0.save_dialog.borrow().as_ref() {
            document.set_save_dialog(picker.clone());
        }
        let view = self.0.close.attach(self.0.window.get(), &document);
        let recovery = self
            .0
            .auto_recovery
            .get()
            .filter(|_| document.0.records.is_some())
            .map(|period| document.auto_recovery(period));
        self.0.kept.borrow_mut().insert(
            document.id(),
            Kept {
                _view: view,
                _recovery: recovery,
            },
        );
        self.0.documents.update(|d| d.push(document.clone()));
        document
    }
    /// Construct an untitled document over the caller's existing model/history.
    pub fn create(&self, model: M) -> Result<Document<M>, DocumentError> {
        let records = self.records()?;
        Ok(self.retain(Document::new(
            model,
            None,
            self.0.codec.clone(),
            self.0.storage.clone(),
            records,
        )))
    }
    /// Open into a new session; concurrent opens of the same path converge on
    /// one owner. An existing document is never overwritten by a failed decode.
    pub async fn open(&self, path: PathBuf) -> Result<Document<M>, DocumentError> {
        let path = normalize(&path);
        if let Some(document) = self.find(&path) {
            return Ok(document);
        }
        self.check_reservation(&path)?;
        let document = Document::open(
            path.clone(),
            self.0.codec.clone(),
            self.0.storage.clone(),
            self.records()?,
        )
        .await?;
        if let Some(existing) = self.find(&path) {
            return Ok(existing);
        }
        self.check_reservation(&path)?;
        Ok(self.retain(document))
    }
    fn check_reservation(&self, path: &Path) -> Result<(), DocumentError> {
        if self.0.documents.peek().iter().any(|d| {
            d.state_signal()
                .peek()
                .destination
                .as_deref()
                .is_some_and(|p| normalize(p) == path)
        }) {
            Err(DocumentError::Busy)
        } else {
            Ok(())
        }
    }
    /// Open using the existing native picker; None is ordinary cancellation.
    pub async fn choose_open(
        &self,
        picker: crate::FileDialog,
    ) -> Result<Option<Document<M>>, DocumentError> {
        match picker.open_file_async().await {
            Some(path) => self.open(path).await.map(Some),
            None => Ok(None),
        }
    }
    /// Recover an envelope the application holds as a dirty untitled draft;
    /// the original file is never overwritten. The draft is a new document
    /// with a recovery identity of its own: nothing ties it to a file in the
    /// recovery store, so saving or closing it removes only its own recovery
    /// file. For an entry of the store (a
    /// [`DocumentRecord::Recoverable`]), use [`Self::recover_record`] or
    /// [`Self::open_recovery`], which keep the entry's identity; recovering a
    /// store entry through this method leaves the entry in the store and it
    /// is offered again.
    pub fn recover(&self, record: DocumentRecovery) -> Result<Document<M>, DocumentError> {
        let d = Document::recover(
            record,
            self.0.codec.clone(),
            self.0.storage.clone(),
            self.records()?,
        )?;
        Ok(self.retain(d))
    }
    /// Recover a catalog entry under its original recovery identity. Successful
    /// save/discard then cleans this exact entry, rather than leaving a duplicate.
    /// The entry's contents are read through the workspace's storage, the one
    /// that wrote them.
    pub async fn recover_record(
        &self,
        id: &DocumentRecoveryId,
    ) -> Result<Document<M>, DocumentError> {
        let app_id = self
            .0
            .app_id
            .clone()
            .ok_or_else(|| DocumentError::Failed("recovery is not configured".into()))?;
        let store = DocumentRecoveryStore::for_app(&app_id).map_err(super::failed)?;
        let record = openapp_async::unblock({
            let (store, id, storage) = (store.clone(), id.clone(), self.0.storage.clone());
            move || store.read(&id, &*storage)
        })
        .await
        .map_err(super::failed)?;
        let mut records = DocumentRecords::new(app_id, store, id.clone());
        records.recent_capacity = self.0.recent_capacity.get();
        if self
            .0
            .documents
            .peek()
            .iter()
            .any(|d| d.0.records.as_ref().is_some_and(|r| &r.recovery_id == id))
        {
            return Err(DocumentError::Busy);
        }
        let document = Document::recover(
            record,
            self.0.codec.clone(),
            self.0.storage.clone(),
            Some(records),
        )?;
        Ok(self.retain(document))
    }
    /// Lookup without opening or reloading a file.
    pub fn find(&self, path: &Path) -> Option<Document<M>> {
        let path = normalize(path);
        self.0
            .documents
            .peek()
            .iter()
            .find(|d| {
                d.state_signal()
                    .peek()
                    .location
                    .as_deref()
                    .is_some_and(|p| normalize(p) == path)
            })
            .cloned()
    }
    /// Current retained documents; these aliases share all live state.
    pub fn documents(&self) -> Vec<Document<M>> {
        self.0.documents.peek()
    }
    /// The retained documents, in the order they were created, opened or
    /// recovered; key a list of editors by [`Document::id`].
    pub fn documents_signal(&self) -> ReadSignal<Vec<Document<M>>> {
        self.0.documents.read_only()
    }
    /// Close a document for good, after the application resolved its leave
    /// decision (saved, or the user chose to discard) and removed its views:
    /// [`Self::release`] it and end its recovery ([`Document::close`]). The
    /// recovery file is deleted even if the caller drops its last handle
    /// right after this call, and after a recovery write still in progress.
    /// [`Self::records_signal`] is re-read once the file is gone.
    ///
    /// It never refuses and does not ask: closing a dirty document this way
    /// discards its unsaved changes. Ask first with the close coordinator
    /// ([`Self::close_coordinator`]) or the document's
    /// [`session`](Document::session).
    pub fn close(&self, document: &Document<M>) {
        self.release(document);
        if let Some(removed) = document.end_recovery() {
            let weak = Rc::downgrade(&self.0);
            // Not tied to a scope: the listing follows whenever the deletion
            // lands, if the workspace is still there.
            let _ = openapp_async::spawn_local(async move {
                let _ = removed.await;
                if let Some(catalog) = weak.upgrade() {
                    if let Some(records) = catalog.records.get() {
                        records.refresh();
                    }
                }
            });
        }
    }
    /// Stop retaining a document without ending it: its close registration
    /// and recovery timer end here; other handles keep the owner alive and
    /// its recovery file stays in the store. For a document the application
    /// goes on holding outside the workspace. To close a document, use
    /// [`Self::close`]: releasing and then dropping a document leaves its
    /// recovery file behind, offered as a draft by the next listing.
    pub fn release(&self, document: &Document<M>) {
        let kept = self.0.kept.borrow_mut().remove(&document.id());
        drop(kept);
        self.0
            .documents
            .update(|d| d.retain(|d| !Rc::ptr_eq(&d.0, &document.0)));
    }
    fn opening(&self) -> &ScopedTask<DocumentOpenRequest, (), (), DocumentError> {
        self.0.opening.get_or_init(|| {
            let weak = Rc::downgrade(&self.0);
            self.0.scope.task(
                ProgressDelivery::Latest,
                move |request, _| {
                    let workspace = weak.upgrade().map(DocumentWorkspace);
                    async move {
                        let Some(workspace) = workspace else {
                            return Err(DocumentError::Retired);
                        };
                        match request {
                            DocumentOpenRequest::Picker => {
                                let picker = workspace.0.open_dialog.borrow().clone();
                                workspace.choose_open(picker).await.map(drop)
                            }
                            DocumentOpenRequest::Path(path) => workspace.open(path).await.map(drop),
                            DocumentOpenRequest::Paths(paths) => {
                                let mut first = Ok(());
                                for path in paths {
                                    if let Err(error) = workspace.open(path).await {
                                        first = first.and(Err(error));
                                    }
                                }
                                first
                            }
                            DocumentOpenRequest::Recovery(id) => {
                                workspace.recover_record(&id).await.map(drop)
                            }
                        }
                    }
                },
                |_: ()| {},
            )
        })
    }
    /// Serve `request` with the workspace's one open operation; the document
    /// lands in [`Self::documents_signal`]. Refused (`false`) while another
    /// request is pending.
    pub fn request_open(&self, request: DocumentOpenRequest) -> bool {
        self.opening().submit(request)
    }
    /// Ask the user with the native open picker ([`Self::with_open_dialog`]);
    /// cancelling opens nothing.
    pub fn open_picker(&self) -> bool {
        self.request_open(DocumentOpenRequest::Picker)
    }
    /// Open `path`, or bring back the document already open there.
    pub fn open_path(&self, path: impl Into<PathBuf>) -> bool {
        self.request_open(DocumentOpenRequest::Path(path.into()))
    }
    /// Open a group of files as one request, in order: what the system hands
    /// an application when the user opens several files at once
    /// ([`WidgetApp::opened_documents`](crate::WidgetApp::opened_documents)
    /// delivers each group as one `Vec<PathBuf>`). A file that fails does not
    /// stop the ones after it; [`Self::error_signal`] then carries the first
    /// error. Refused (`false`) as a whole while another request is pending,
    /// which is why a group goes in one call and not one [`Self::open_path`]
    /// per file.
    ///
    /// ```ignore
    /// let workspace = workspace.clone();
    /// app.opened_documents().listen(move |paths| {
    ///     workspace.open_paths(paths);
    /// });
    /// ```
    pub fn open_paths(&self, paths: impl IntoIterator<Item = impl Into<PathBuf>>) -> bool {
        self.request_open(DocumentOpenRequest::Paths(
            paths.into_iter().map(Into::into).collect(),
        ))
    }
    /// Recover an earlier session's draft as an untitled dirty document.
    pub fn open_recovery(&self, id: DocumentRecoveryId) -> bool {
        self.request_open(DocumentOpenRequest::Recovery(id))
    }
    /// Open what a [`DocumentRecord`] names: a recent file or a recoverable
    /// draft. An unreadable record opens nothing (`false`).
    pub fn open_record(&self, record: &DocumentRecord) -> bool {
        record
            .open_request()
            .is_some_and(|request| self.request_open(request))
    }
    /// Whether an open request is being served.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.opening().pending_signal()
    }
    /// Why the last open request failed; `None` once a later one succeeds or
    /// while one is pending.
    pub fn error_signal(&self) -> ReadSignal<Option<DocumentError>> {
        let state = self.opening().state_signal();
        openapp_signals::derived_with_eq(
            |a, b| a == b,
            move || match state.get() {
                TaskState::Failed(error) => Some(error),
                _ => None,
            },
        )
    }
    fn records_resource(&self) -> &ScopedResource<Vec<DocumentRecord>, DocumentIoError> {
        self.0.records.get_or_init(|| {
            let documents = self.0.documents.read_only();
            let app_id = self.0.app_id.clone();
            let storage = self.0.storage.clone();
            let weak = Rc::downgrade(&self.0);
            self.0.scope.run(|| {
                openapp_widget::scoped_resource(
                    move || {
                        // Refresh after any document opens, saves, recovers or closes.
                        let documents = documents.get();
                        for document in &documents {
                            let _ = document.state_signal().get();
                        }
                        documents
                            .iter()
                            .filter_map(|d| d.0.records.as_ref().map(|r| r.recovery_id.clone()))
                            .collect::<Vec<_>>()
                    },
                    move |owned: Vec<DocumentRecoveryId>| {
                        let app_id = app_id.clone();
                        let storage = storage.clone();
                        let capacity = weak
                            .upgrade()
                            .map_or(DocumentRecords::DEFAULT_RECENT_CAPACITY, |catalog| {
                                catalog.recent_capacity.get()
                            });
                        openapp_async::unblock(move || match app_id {
                            Some(app_id) => list_records(&app_id, capacity, &*storage, &owned),
                            None => Ok(Vec::new()),
                        })
                    },
                )
            })
        })
    }
    /// Recent files, then recoverable drafts and unreadable recovery files of
    /// earlier sessions (never one of this workspace's own open documents).
    /// Re-read whenever a retained document opens, saves, recovers, is
    /// released or closed; [`Self::refresh_records`] re-reads on demand.
    /// Empty without an app id.
    ///
    /// Recovery files are found in the native recovery directory and their
    /// contents are read through the workspace's storage. A recent-files
    /// store that cannot be read or decoded fails the whole listing with
    /// that error; [`RecentDocuments::clear`](crate::RecentDocuments::clear)
    /// replaces the record.
    pub fn records_signal(&self) -> ReadSignal<Loadable<Vec<DocumentRecord>, DocumentIoError>> {
        self.records_resource().state_signal()
    }
    /// Re-read [`Self::records_signal`] now.
    pub fn refresh_records(&self) {
        self.records_resource().refresh();
    }
}
/// `button(..).submits(&workspace, request)`: a click serves `request` with
/// [`DocumentWorkspace::request_open`] (refused while one is pending — pair it
/// with `.disabled(workspace.pending_signal())`).
impl<M: DocumentModel> openapp_widget::__private::SubmitDoor<DocumentOpenRequest>
    for DocumentWorkspace<M>
{
    fn submit_door(&self) -> Rc<dyn Fn(DocumentOpenRequest) -> bool> {
        let workspace = self.clone();
        Rc::new(move |request| workspace.request_open(request))
    }
    fn pending_door(&self) -> ReadSignal<bool> {
        self.pending_signal()
    }
}
/// `button(..).refreshes(&workspace)`: a click re-reads
/// [`DocumentWorkspace::records_signal`] ([`DocumentWorkspace::refresh_records`]).
impl<M: DocumentModel> openapp_widget::__private::RefreshDoor for DocumentWorkspace<M> {
    fn refresh_door(&self) -> Rc<dyn Fn()> {
        let workspace = self.clone();
        Rc::new(move || workspace.refresh_records())
    }
    fn pending_door(&self) -> ReadSignal<bool> {
        self.records_resource().pending_signal()
    }
}
impl DocumentWorkspace<crate::TextDocument> {
    /// Create and retain a new empty untitled text document.
    pub fn new_document(&self) -> Result<Document<crate::TextDocument>, DocumentError> {
        self.create(crate::TextDocument::empty())
    }
}
fn list_records(
    app_id: &str,
    recent_capacity: usize,
    storage: &dyn DocumentStorage,
    owned: &[DocumentRecoveryId],
) -> Result<Vec<DocumentRecord>, DocumentIoError> {
    let mut records: Vec<_> = RecentDocuments::new(app_id, recent_capacity)
        .list()?
        .into_iter()
        .take(recent_capacity)
        .map(DocumentRecord::Recent)
        .collect();
    for entry in DocumentRecoveryStore::for_app(app_id)?.list_with(storage)? {
        records.push(match (entry.id, entry.record) {
            (Some(id), _) if owned.contains(&id) => continue,
            (Some(id), Ok(record)) => DocumentRecord::Recoverable {
                id,
                location: record.location,
            },
            (_, Err(error)) => DocumentRecord::Unreadable {
                path: entry.path,
                error,
            },
            (None, Ok(_)) => DocumentRecord::Unreadable {
                path: entry.path,
                error: DocumentIoError::new(
                    openapp_platform_services::DocumentIoErrorKind::InvalidIdentity,
                    "recovery file is not named by a recovery identity",
                ),
            },
        });
    }
    Ok(records)
}
