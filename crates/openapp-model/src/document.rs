//! Document identity and save/leave coordination over an existing model owner.
use openapp_signals::{ReadSignal, Signal};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

/// A document model remains the sole owner of editable content and saved state.
/// Snapshots must be independent immutable values, never aliases to mutable data.
///
/// User-implementable: required `Snapshot`, `Savepoint`, `is_dirty`, `mark_unsaved`, `capture`, `matches`, `acknowledge`.
pub trait DocumentModel: Clone + 'static {
    /// Persistent content passed to an application codec.
    type Snapshot: 'static;
    /// Identity of an exact captured state, tied to this model incarnation.
    type Savepoint: Clone + 'static;
    /// Track and read whether committed content differs from the saved state.
    fn is_dirty(&self) -> bool;
    /// Mark recovered/imported content as requiring an explicit save.
    fn mark_unsaved(&self);
    /// Capture only settled content. Refuse active previews/composition.
    fn capture(&self) -> Result<(Self::Savepoint, Self::Snapshot), DocumentError>;
    /// Whether the current content is still exactly this captured state.
    fn matches(&self, point: &Self::Savepoint) -> bool;
    /// Acknowledge only a successfully written snapshot.
    fn acknowledge(&self, point: &Self::Savepoint) -> Result<(), DocumentError>;
}

/// Refusal/failure at a document operation boundary.
/// Returned by [`DocumentSession`] admission and by the document workflows built on it;
/// a refusal never changes the document's content or saved state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// Another document operation is in progress.
    Busy,
    /// An editor must settle composition or an edit preview first.
    Unsettled,
    /// The document owner was retired.
    Retired,
    /// A reply belongs to a superseded request or another document.
    Stale,
    /// No location has been chosen yet.
    NoLocation,
    /// The opened file changed on disk; explicit overwrite authorization is required.
    ExternalChange,
    /// Codec or storage failure; the original error remains visible to the app.
    Failed(String),
}
impl std::fmt::Display for DocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "Another document operation is in progress",
            Self::Unsettled => "Finish composition or the edit preview before saving or closing",
            Self::Retired => "This document has been closed",
            Self::Stale => "The document changed; confirm the operation again",
            Self::NoLocation => "Choose a location with Save As",
            Self::ExternalChange => {
                "The file changed on disk; choose Save As or explicitly overwrite it"
            }
            Self::Failed(message) => message,
        })
    }
}
impl std::error::Error for DocumentError {}

/// The one operation state. Pending UI is derived from this value.
/// Published in [`DocumentState::phase`]; only `Idle` admits a new save, open or recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentPhase {
    /// Ready to accept an operation.
    Idle,
    /// A destination picker owns the request.
    Choosing,
    /// A captured snapshot is being written.
    Saving,
    /// Recovery is being written without acknowledging the normal savepoint.
    Recovering,
    /// The owner has been disposed.
    Retired,
}
/// Session metadata; content, history and saved checkpoint stay in the model.
/// Published by [`DocumentSession::state_signal`] as a tracked signal for status and menu UI.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentState {
    /// Last successfully opened/saved location, never a tentative picker result.
    pub location: Option<PathBuf>,
    /// Tentative destination reserved by the active save, never the committed location.
    pub destination: Option<PathBuf>,
    /// Current operation.
    pub phase: DocumentPhase,
    /// Last operation failure; starting another operation clears it. A
    /// background recovery write ([`DocumentSession::begin_background_recovery`])
    /// is not one the user started, so it leaves another operation's failure.
    pub error: Option<DocumentError>,
}
struct Inner<M: DocumentModel> {
    model: M,
    state: Signal<DocumentState>,
    identity: Arc<()>,
    generation: Cell<u64>,
    leave: RefCell<Option<(u64, M::Savepoint)>>,
    /// Whether the published error is a recovery write's own.
    recovery_failed: Cell<bool>,
}
/// Retained document metadata and operation admission, independent of a view.
/// It owns location, phase and error ([`DocumentState`]) for one [`DocumentModel`]; content,
/// history and the saved baseline stay in the model. Clones share the same session.
pub struct DocumentSession<M: DocumentModel>(Rc<Inner<M>>);
impl<M: DocumentModel> Clone for DocumentSession<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
/// A captured write request. Its checkpoint never travels to the storage worker.
/// [`DocumentSession`] binds the snapshot, the destination and the saved identity here,
/// so a successful write acknowledges exactly the content that was captured.
pub struct DocumentSave<M: DocumentModel> {
    owner: Arc<()>,
    generation: u64,
    point: M::Savepoint,
    /// Exact persistent payload for this save.
    snapshot: M::Snapshot,
    /// Destination admitted for this request.
    location: PathBuf,
}
impl<M: DocumentModel> DocumentSave<M> {
    /// Immutable content captured together with this request's saved identity.
    pub fn snapshot(&self) -> &M::Snapshot {
        &self.snapshot
    }
    /// Destination bound to this exact request.
    pub fn location(&self) -> &std::path::Path {
        &self.location
    }
}
/// An opaque confirmation tied to a document and an exact content identity.
/// Obtained from [`DocumentSession`] when a leave (close, quit) needs confirmation and
/// checked again before teardown, so an edit made afterwards needs a fresh decision.
#[derive(Clone)]
pub struct DocumentLeave {
    owner: Arc<()>,
    generation: u64,
}
/// What a leave confirmation authorizes, passed to
/// [`DocumentSession::check_leave`] / [`DocumentSession::resolve_leave`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeaveIntent {
    /// Leave only a saved document: no unsaved changes and no error.
    RequireSaved,
    /// Leave and discard the unsaved changes the user confirmed: allowed only
    /// while the content is exactly what the confirmation was requested for.
    DiscardChanges,
}
/// Result of a leave decision. Anything but `Allowed` keeps the document open.
/// Answered for a [`DocumentLeave`] token against the document's current content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveResolution {
    /// The document may be closed.
    Allowed,
    /// Keep the document open.
    Cancelled,
    /// Leaving is not allowed as things stand
    /// ([`check_leave`](DocumentSession::check_leave) keeps the confirmation
    /// pending, [`resolve_leave`](DocumentSession::resolve_leave) consumes
    /// it). An operation is in progress or the model is unsettled; or, for [`LeaveIntent::DiscardChanges`], the content is no longer what the
    /// confirmation was requested for; or, for [`LeaveIntent::RequireSaved`],
    /// the document has unsaved changes or its last operation failed. That
    /// last case is answered for a document that was already dirty when the
    /// confirmation was requested, with nothing changed since: `Changed`
    /// there means "not saved", so save and check again, or ask the user
    /// about discarding.
    Changed,
    /// This confirmation is no longer pending.
    Stale,
}
impl<M: DocumentModel> DocumentSession<M> {
    /// Construct over the existing model. `location` must describe its actual
    /// loaded/saved baseline; constructing does not manufacture a clean model.
    pub fn new(model: M, location: Option<PathBuf>) -> Self {
        Self(Rc::new(Inner {
            model,
            state: Signal::new(DocumentState {
                location,
                destination: None,
                phase: DocumentPhase::Idle,
                error: None,
            }),
            identity: Arc::new(()),
            generation: Cell::new(0),
            leave: RefCell::new(None),
            recovery_failed: Cell::new(false),
        }))
    }
    /// The one editable model owner.
    pub fn model(&self) -> &M {
        &self.0.model
    }
    /// Observe session metadata.
    pub fn state_signal(&self) -> ReadSignal<DocumentState> {
        self.0.state.read_only()
    }
    /// Read tracked model dirty state without maintaining a duplicate flag.
    pub fn is_dirty(&self) -> bool {
        self.0.model.is_dirty()
    }
    fn idle(&self) -> Result<(), DocumentError> {
        match self.0.state.peek().phase {
            DocumentPhase::Idle => Ok(()),
            DocumentPhase::Retired => Err(DocumentError::Retired),
            _ => Err(DocumentError::Busy),
        }
    }
    /// Advance the operation generation. Saturates: 2^64 operations are not
    /// reachable in one session, and a public operation never panics.
    fn next(&self) -> u64 {
        let n = self.0.generation.get().saturating_add(1);
        self.0.generation.set(n);
        n
    }
    /// Reserve a picker before its first asynchronous poll.
    pub fn begin_choose(&self) -> Result<(), DocumentError> {
        self.idle()?;
        self.next();
        self.0.recovery_failed.set(false);
        self.0.state.update(|s| {
            s.phase = DocumentPhase::Choosing;
            s.error = None;
        });
        Ok(())
    }
    /// Finish the current picker. Cancellation never changes the committed path.
    pub fn finish_choose(&self) -> Result<(), DocumentError> {
        if self.0.state.peek().phase != DocumentPhase::Choosing {
            return Err(DocumentError::Stale);
        }
        self.0.state.update(|s| s.phase = DocumentPhase::Idle);
        Ok(())
    }
    /// Admit one snapshot. Save As changes location only after success.
    pub fn begin_save(&self, location: Option<PathBuf>) -> Result<DocumentSave<M>, DocumentError> {
        self.idle()?;
        let location = location
            .or_else(|| self.0.state.peek().location)
            .ok_or(DocumentError::NoLocation)?;
        let (point, snapshot) = self.0.model.capture()?;
        let generation = self.next();
        self.0.recovery_failed.set(false);
        self.0.state.update(|s| {
            s.phase = DocumentPhase::Saving;
            s.destination = Some(location.clone());
            s.error = None;
        });
        Ok(DocumentSave {
            owner: self.0.identity.clone(),
            generation,
            point,
            snapshot,
            location,
        })
    }
    /// Whether this captured save still names current content.
    pub fn matches_save(&self, request: &DocumentSave<M>) -> bool {
        Arc::ptr_eq(&self.0.identity, &request.owner) && self.0.model.matches(&request.point)
    }
    /// Accept a physical write result. Later model edits remain dirty.
    pub fn finish_save(
        &self,
        request: &DocumentSave<M>,
        result: Result<(), DocumentError>,
    ) -> Result<(), DocumentError> {
        if !Arc::ptr_eq(&request.owner, &self.0.identity)
            || request.generation != self.0.generation.get()
            || self.0.state.peek().phase != DocumentPhase::Saving
        {
            return Err(DocumentError::Stale);
        }
        let result = result.and_then(|()| self.0.model.acknowledge(&request.point));
        self.0.state.update(|s| {
            s.phase = DocumentPhase::Idle;
            s.destination = None;
            s.error = result.as_ref().err().cloned();
            if result.is_ok() {
                s.location = Some(request.location.clone());
            }
        });
        result
    }
    /// Record an operation error before a snapshot could be captured.
    pub fn report_error(&self, error: DocumentError) {
        let state = self.0.state.peek();
        if state.phase != DocumentPhase::Retired {
            // Reporting a recovery's own failure again does not make it a save's.
            if state.error.as_ref() != Some(&error) {
                self.0.recovery_failed.set(false);
            }
            self.0.state.update(|s| {
                s.phase = DocumentPhase::Idle;
                s.destination = None;
                s.error = Some(error);
            });
        }
    }
    /// Reserve recovery independently from ordinary save acknowledgement.
    pub fn begin_recovery(&self) -> Result<M::Snapshot, DocumentError> {
        self.recovery(true)
    }
    /// [`begin_recovery`](Self::begin_recovery) for a write the application makes
    /// on its own, such as a timer's. A failed save stays reported until the user
    /// acts on it; only an earlier recovery failure is cleared.
    #[doc(hidden)]
    pub fn begin_background_recovery(&self) -> Result<M::Snapshot, DocumentError> {
        self.recovery(self.0.recovery_failed.get())
    }
    fn recovery(&self, clear_error: bool) -> Result<M::Snapshot, DocumentError> {
        self.idle()?;
        let (_, snapshot) = self.0.model.capture()?;
        self.next();
        self.0.recovery_failed.set(false);
        self.0.state.update(|s| {
            s.phase = DocumentPhase::Recovering;
            if clear_error {
                s.error = None;
            }
        });
        Ok(snapshot)
    }
    /// Finish recovery. It must never acknowledge the original document.
    pub fn finish_recovery(&self, result: Result<(), DocumentError>) {
        if self.0.state.peek().phase == DocumentPhase::Recovering {
            self.0.recovery_failed.set(result.is_err());
            self.0.state.update(|s| {
                s.phase = DocumentPhase::Idle;
                if let Err(error) = result {
                    s.error = Some(error);
                }
            });
        }
    }
    /// Begin/reuse a close confirmation. Even a clean document requires an idle,
    /// settled model; no caller can close through an outstanding write.
    pub fn request_leave(&self) -> Result<DocumentLeave, DocumentError> {
        self.idle()?;
        if let Some((generation, _)) = &*self.0.leave.borrow() {
            return Ok(DocumentLeave {
                owner: self.0.identity.clone(),
                generation: *generation,
            });
        }
        let (point, _) = self.0.model.capture()?;
        let generation = self.next();
        self.0.leave.replace(Some((generation, point)));
        Ok(DocumentLeave {
            owner: self.0.identity.clone(),
            generation,
        })
    }
    /// Validate a confirmation without consuming it, for atomic multi-document close.
    pub fn check_leave(&self, request: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution {
        if !Arc::ptr_eq(&request.owner, &self.0.identity) {
            return LeaveResolution::Stale;
        }
        let pending = self.0.leave.borrow();
        let Some((generation, point)) = pending.as_ref() else {
            return LeaveResolution::Stale;
        };
        if *generation != request.generation {
            return LeaveResolution::Stale;
        }
        let discard = intent == LeaveIntent::DiscardChanges;
        if self.idle().is_err()
            || self.0.model.capture().is_err()
            || (discard && !self.0.model.matches(point))
            || (!discard && (self.is_dirty() || self.0.state.peek().error.is_some()))
        {
            LeaveResolution::Changed
        } else {
            LeaveResolution::Allowed
        }
    }
    /// Consume a confirmation only after checking its content and operation identity.
    pub fn resolve_leave(&self, request: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution {
        let result = self.check_leave(request, intent);
        if result != LeaveResolution::Stale {
            self.0.leave.borrow_mut().take();
        }
        result
    }
    /// Cancel exactly this prompt.
    pub fn cancel_leave(&self, request: &DocumentLeave) -> LeaveResolution {
        if !Arc::ptr_eq(&request.owner, &self.0.identity) {
            return LeaveResolution::Stale;
        }
        let mut p = self.0.leave.borrow_mut();
        if p.as_ref().is_some_and(|(g, _)| *g == request.generation) {
            p.take();
            LeaveResolution::Cancelled
        } else {
            LeaveResolution::Stale
        }
    }
    /// Retire delivery. Physical IO owns its independent lease until it exits.
    pub fn retire(&self) {
        self.next();
        self.0.leave.borrow_mut().take();
        self.0.state.update(|s| s.phase = DocumentPhase::Retired);
    }
}
impl<T: Clone + PartialEq + 'static> DocumentModel for crate::EditStore<T> {
    type Snapshot = T;
    type Savepoint = crate::EditCheckpoint<T>;
    fn is_dirty(&self) -> bool {
        self.status_signal().get().dirty
    }
    fn mark_unsaved(&self) {
        crate::EditStore::mark_unsaved(self);
    }
    fn capture(&self) -> Result<(Self::Savepoint, T), DocumentError> {
        let p = self.checkpoint().map_err(|_| DocumentError::Unsettled)?;
        let v = p.value().clone();
        Ok((p, v))
    }
    fn matches(&self, p: &Self::Savepoint) -> bool {
        self.matches_checkpoint(p)
    }
    fn acknowledge(&self, p: &Self::Savepoint) -> Result<(), DocumentError> {
        self.acknowledge_saved(p).map_err(|_| DocumentError::Stale)
    }
}
