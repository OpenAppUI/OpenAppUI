//! One visible preview lease over the existing native model and transaction.
use super::*;
use crate::{
    DocEditState, DocGridSelection, DocHistoryCheckpoint, DocHistorySnapshot, DocTransactionError,
    DocTransactionOutcome,
};
mod formatting;
mod reviews;
pub use reviews::{DocReview, DocReviewAppend, DocReviewDecision, DocReviewId, DocReviewStatus};

/// A preview refusal. Ordinary edits remain available while a preview is open.
/// The variants distinguish transaction refusals from preview lease ownership, busy input and a
/// closed token without blocking unrelated ordinary edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocPreviewError<E = ()> {
    /// The same native transaction refused the edit or publication.
    Edit(DocTransactionError<E>),
    /// This shared document already has an open preview (possibly another view).
    AlreadyActive,
    /// Settle the editor's existing composition or pointer gesture first.
    InputBusy,
    /// The token was finished or invalidated.
    Closed,
    /// Preview lease identities are exhausted; the document is unchanged.
    IdExhausted,
    /// Use update for a single preview, append_review for an ordered queue.
    WrongMode,
    /// Settle a review before adding more than the existing native history budget.
    ReviewLimit,
    /// This live queue does not own the supplied review identity.
    UnknownReview,
    /// The selected bytes cannot be proven to correspond in every review source.
    FormatConflict,
}
impl<E: std::fmt::Debug> std::fmt::Display for DocPreviewError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Edit(error) => write!(f, "preview edit refused: {error}"),
            Self::AlreadyActive => f.write_str("this document already has an open preview"),
            Self::InputBusy => f.write_str("finish composition or pointer input first"),
            Self::Closed => f.write_str("the preview token is closed"),
            Self::IdExhausted => f.write_str("preview identities are exhausted"),
            Self::WrongMode => {
                f.write_str("the preview is in the other mode (single update or review queue)")
            }
            Self::ReviewLimit => f.write_str("settle a review before adding more"),
            Self::UnknownReview => f.write_str("this queue does not own that review"),
            Self::FormatConflict => {
                f.write_str("the selection does not correspond in every review source")
            }
        }
    }
}
impl<E: std::fmt::Debug + 'static> std::error::Error for DocPreviewError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Edit(error) => Some(error),
            _ => None,
        }
    }
}
impl<E> DocPreviewError<E> {
    /// Transform a callback rejection without changing native refusal reasons.
    pub fn map_rejected<F>(self, f: impl FnOnce(E) -> F) -> DocPreviewError<F> {
        use DocTransactionError::*;
        match self {
            Self::Edit(e) => DocPreviewError::Edit(match e {
                StaleRevision { expected, actual } => StaleRevision { expected, actual },
                Borrowed => Borrowed,
                Rejected(e) => Rejected(f(e)),
                InvalidEditState => InvalidEditState,
                EditDenied => EditDenied,
            }),
            Self::AlreadyActive => DocPreviewError::AlreadyActive,
            Self::InputBusy => DocPreviewError::InputBusy,
            Self::Closed => DocPreviewError::Closed,
            Self::IdExhausted => DocPreviewError::IdExhausted,
            Self::WrongMode => DocPreviewError::WrongMode,
            Self::ReviewLimit => DocPreviewError::ReviewLimit,
            Self::UnknownReview => DocPreviewError::UnknownReview,
            Self::FormatConflict => DocPreviewError::FormatConflict,
        }
    }
}
fn control<E>(error: DocPreviewError) -> DocPreviewError<E> {
    error.map_rejected(|()| unreachable!("control operation cannot reject a callback"))
}
struct Hooks {
    valid: Rc<dyn Fn() -> bool>,
    restored: Rc<dyn Fn()>,
    cancel_valid: Option<Rc<dyn Fn() -> bool>>,
}
pub(super) struct PendingCancel {
    id: u64,
    origin: u64,
    expected: u64,
    original: Rc<RichDocModel>,
    hooks: Option<Hooks>,
}
/// Immutable committed-prefix export input shared with the native review owner.
/// Captures remain historical after later verdicts. Inspection grants no mutable
/// document, session or history restore authority; persistence policy is the host's.
#[derive(Clone)]
pub struct DocCommittedView {
    model: Rc<RichDocModel>,
    checkpoint: DocHistoryCheckpoint,
}
impl DocCommittedView {
    /// The exact committed source at capture time.
    pub fn model(&self) -> &RichDocModel {
        &self.model
    }
    /// Opaque native sidecar key matching this source.
    pub fn checkpoint(&self) -> DocHistoryCheckpoint {
        self.checkpoint.clone()
    }
}

/// An open, visible preview on one shared native document.
///
/// Updates publish native content without owning user history. A valid reject
/// or Drop restores the original content. Ordinary edits are allowed: once the
/// authoritative revision changes outside this token, finishing refuses and
/// Drop releases only the lease, preserving the newer content. This includes
/// edits deliberately based on the visible preview.
///
/// Drop during a public model borrow defers cancellation until a later managed
/// access or mutable-guard release permits it. That boundary rechecks revision
/// and editor checkpoints; it never overwrites a newer edit.
#[must_use = "retain the preview until Accept or Reject; Drop requests cancellation"]
pub struct DocPreview {
    model: SharedRichDocModel,
    id: u64,
    expected: u64,
    original: Option<Rc<RichDocModel>>,
    queued: bool,
    reviews: Vec<reviews::ReviewTurn>,
    checkpoint: DocHistoryCheckpoint,
    base_checkpoint: DocHistoryCheckpoint,
    base_source: DocHistoryCheckpoint,
    changed: bool,
    hooks: Option<Hooks>,
}
impl SharedRichDocModel {
    /// Start the sole preview on this shared document at an explicit revision.
    pub(super) fn start_preview(&self, start_revision: u64) -> Result<DocPreview, DocPreviewError> {
        self.start_preview_config(start_revision, false, None)
    }
    pub(super) fn start_preview_config(
        &self,
        start_revision: u64,
        queued: bool,
        checkpoint: Option<DocHistoryCheckpoint>,
    ) -> Result<DocPreview, DocPreviewError> {
        self.drain_preview_cancel();
        let model = self
            .inner
            .model
            .try_borrow()
            .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
        if model.version() != start_revision {
            return Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                expected: start_revision,
                actual: model.version(),
            }));
        }
        if self.inner.preview_owner.get().is_some() {
            return Err(DocPreviewError::AlreadyActive);
        }
        let id = self.inner.next_preview.get();
        let next = id.checked_add(1).ok_or(DocPreviewError::IdExhausted)?;
        let original = Rc::new(model.clone());
        let checkpoint = checkpoint.unwrap_or_else(DocHistoryCheckpoint::new);
        self.inner.next_preview.set(next);
        self.inner.preview_owner.set(Some(id));
        Ok(DocPreview {
            model: self.clone(),
            id,
            expected: start_revision,
            original: Some(original),
            changed: false,
            hooks: None,
            queued,
            reviews: Vec::new(),
            base_source: checkpoint.clone(),
            base_checkpoint: checkpoint.clone(),
            checkpoint,
        })
    }
    pub(super) fn drain_preview_cancel(&self) {
        let Some(pending) = self.inner.pending_cancel.borrow_mut().take() else {
            return;
        };
        if self.inner.preview_owner.get() != Some(pending.id) {
            return;
        }
        let Ok(mut model) = self.inner.model.try_borrow_mut() else {
            *self.inner.pending_cancel.borrow_mut() = Some(pending);
            return;
        };
        let valid = model.version() == pending.expected
            && pending
                .hooks
                .as_ref()
                .is_none_or(|hooks| (hooks.cancel_valid.as_ref().unwrap_or(&hooks.valid))());
        if valid {
            model.restore(&pending.original);
        }
        drop(model);
        self.inner.preview_owner.set(None);
        if valid {
            if let Some(hooks) = pending.hooks {
                (hooks.restored)();
            }
            // Deferred reads from another view must preserve the preview origin.
            Self {
                inner: self.inner.clone(),
                origin: pending.origin,
            }
            .publish();
        }
    }
}
impl DocPreview {
    /// Read the committed prefix without a verdict, callback, rollback, session
    /// mutation or deferred-cancellation drain. Stale/borrowed reads are refusals
    /// and leave the live token intact, so persistence can be retried safely.
    pub fn committed_view(&self) -> Result<DocCommittedView, DocPreviewError> {
        let original = self.original.as_ref().ok_or(DocPreviewError::Closed)?;
        if self.model.inner.preview_owner.get() != Some(self.id) {
            return Err(DocPreviewError::Closed);
        }
        let model = self
            .model
            .inner
            .model
            .try_borrow()
            .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
        let actual = model.version();
        if actual != self.expected {
            return Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                expected: self.expected,
                actual,
            }));
        }
        Ok(DocCommittedView {
            model: original.clone(),
            checkpoint: self.base_checkpoint.clone(),
        })
    }
    /// The authoritative revision expected by this token, not a second clock.
    pub fn expected_revision(&self) -> u64 {
        self.expected
    }
    /// Whether this token can still be used.
    pub fn is_closed(&self) -> bool {
        self.original.is_none()
    }
    fn release(&mut self) {
        if self.model.inner.preview_owner.get() == Some(self.id) {
            self.model.inner.preview_owner.set(None);
        }
        self.original.take();
        self.hooks.take();
        self.reviews.clear();
    }
    /// Native editor bridge: callbacks must contain weak view owners only.
    #[doc(hidden)]
    pub(crate) fn set_cancel_hooks(
        &mut self,
        valid: Rc<dyn Fn() -> bool>,
        restored: Box<dyn Fn()>,
    ) {
        self.hooks = Some(Hooks {
            valid,
            restored: Rc::from(restored),
            cancel_valid: None,
        });
    }
    /// Native view bridge: Drop can retain its stricter navigation checkpoint
    /// while explicit selective review uses the current control checkpoint.
    #[doc(hidden)]
    pub(crate) fn set_cancel_guard(&mut self, valid: Rc<dyn Fn() -> bool>) {
        if let Some(hooks) = &mut self.hooks {
            hooks.cancel_valid = Some(valid);
        }
    }
    /// Current immutable content checkpoint; not an authoritative revision.
    pub fn checkpoint(&self) -> DocHistoryCheckpoint {
        self.checkpoint.clone()
    }
    /// Native history bridge: whether a visible preview interval needs a verdict.
    #[doc(hidden)]
    pub fn has_changes(&self) -> bool {
        self.changed
    }
    /// Whether this token was constructed for ordered review checkpoints.
    pub fn is_queue(&self) -> bool {
        self.queued
    }
    fn mode(&mut self, queued: bool) -> Result<(), DocPreviewError> {
        self.check_revision()?;
        if self.queued != queued {
            Err(DocPreviewError::WrongMode)
        } else {
            Ok(())
        }
    }
    /// Native view bridge: share the original immutable model checkpoint with
    /// the existing history instead of cloning another rollback model.
    #[doc(hidden)]
    pub fn original_capture(
        &self,
        state: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> Option<DocHistorySnapshot> {
        let model = self.original.as_ref()?;
        state.is_valid_in(model).then(|| {
            DocHistorySnapshot::capture_shared(
                model.clone(),
                state,
                grid,
                Some(self.base_checkpoint.clone()),
            )
        })
    }
    /// Check authoritative revision first, closing stale tokens without rollback.
    #[doc(hidden)]
    pub fn check_revision(&mut self) -> Result<(), DocPreviewError> {
        if self.is_closed() {
            return Err(DocPreviewError::Closed);
        }
        let actual = self
            .model
            .inner
            .model
            .try_borrow()
            .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?
            .version();
        if actual != self.expected {
            let expected = self.expected;
            self.release();
            return Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                expected,
                actual,
            }));
        }
        Ok(())
    }
    /// Check the same editor checkpoint without accessing layout or history anew.
    #[doc(hidden)]
    pub fn validate(&mut self) -> Result<(), DocPreviewError> {
        self.check_revision()?;
        if self.hooks.as_ref().is_some_and(|hooks| !(hooks.valid)()) {
            self.release();
            return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
        }
        Ok(())
    }
    /// Publish one atomic mutable single-preview update with no history entry.
    pub fn update<R, E>(
        &mut self,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<R>, DocPreviewError<E>> {
        self.mode(false).map_err(control)?;
        let result = self.apply_update(|draft| {
            f(draft).map_err(|e| DocPreviewError::Edit(DocTransactionError::Rejected(e)))
        });
        if result.as_ref().is_ok_and(|out| out.changed) {
            self.checkpoint = DocHistoryCheckpoint::new();
        }
        result
    }
    fn apply_update<R, E>(
        &mut self,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, DocPreviewError<E>>,
    ) -> Result<DocTransactionOutcome<R>, DocPreviewError<E>> {
        self.validate().map_err(control)?;
        let valid = self.hooks.as_ref().map(|hooks| hooks.valid.clone());
        let result = self.model.transaction(self.expected, |draft| {
            let value = f(draft)?;
            if valid.as_ref().is_some_and(|valid| !valid()) {
                return Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState));
            }
            Ok(value)
        });
        let result = match result {
            Ok(out) => Ok(out),
            Err(DocTransactionError::Rejected(error)) => Err(error),
            Err(DocTransactionError::Borrowed) => {
                Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
            }
            Err(DocTransactionError::StaleRevision { expected, actual }) => {
                Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                    expected,
                    actual,
                }))
            }
            Err(_) => unreachable!("shared preview transaction control error"),
        };
        match result {
            Ok(out) => {
                self.expected = out.revision;
                self.changed |= out.changed;
                Ok(out)
            }
            Err(
                error @ DocPreviewError::Edit(
                    DocTransactionError::StaleRevision { .. }
                    | DocTransactionError::InvalidEditState,
                ),
            ) => {
                self.release();
                Err(error)
            }
            Err(error) => Err(error),
        }
    }
    /// Keep the remaining visible interval; single-preview compatibility adapter.
    pub fn accept(&mut self) -> Result<DocTransactionOutcome<()>, DocPreviewError> {
        self.accept_all().map(|out| DocTransactionOutcome {
            value: (),
            changed: out.changed,
            revision: out.revision,
        })
    }
    /// Restore the remaining visible interval; single-preview adapter.
    pub fn reject(&mut self) -> Result<DocTransactionOutcome<()>, DocPreviewError> {
        self.reject_all().map(|out| DocTransactionOutcome {
            value: (),
            changed: out.changed,
            revision: out.revision,
        })
    }
}
impl Drop for DocPreview {
    fn drop(&mut self) {
        let Some(original) = self.original.take() else {
            return;
        };
        if self.model.inner.preview_owner.get() != Some(self.id) {
            return;
        }
        if !self.changed {
            self.release();
            return;
        }
        *self.model.inner.pending_cancel.borrow_mut() = Some(PendingCancel {
            id: self.id,
            origin: self.model.origin,
            expected: self.expected,
            original,
            hooks: self.hooks.take(),
        });
        self.model.drain_preview_cancel();
    }
}
