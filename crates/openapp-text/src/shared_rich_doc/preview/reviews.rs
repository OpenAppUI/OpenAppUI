//! Ordered immutable checkpoints on the existing visible preview lease.
use super::*;
/// Opaque immutable review identity. Its after checkpoint is the SAME native
/// history token; retaining an ID retains no document or captured payload.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DocReviewId(DocHistoryCheckpoint);
impl DocReviewId {
    /// Native sidecar key after this turn, retained through acceptance/Undo/Redo.
    pub fn checkpoint(&self) -> DocHistoryCheckpoint {
        self.0.clone()
    }
}
openapp_geo::reflexive_eq!(DocReviewId);
/// Current verdict in the live dependency queue. An independently accepted
/// turn remains dependent while an older turn is pending; only an accepted
/// contiguous prefix enters the existing native history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocReviewStatus {
    /// Awaiting an individual or all-remaining verdict.
    Pending,
    /// Accepted independently, still dependent on an older pending turn.
    Accepted,
}
/// Data-only live queue item, in original turn order. It exposes the native
/// identity and independent verdict without retaining a document snapshot or
/// introducing another model or history owner.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocReview {
    /// Native identity of the immutable turn.
    pub id: DocReviewId,
    /// Its independent review verdict.
    pub status: DocReviewStatus,
}
/// Callback result plus native before/after sidecar keys for one append.
/// A successful no-op retains those keys and returns no review identity, so
/// consumers need not manufacture a checkpoint or Undo entry.
#[derive(Debug)]
#[non_exhaustive]
pub struct DocReviewAppend<R> {
    /// None for a successful no-op; no phantom checkpoint is created.
    pub id: Option<DocReviewId>,
    /// Application callback result, never retained by the native controller.
    pub value: R,
    /// Native checkpoint before applying the turn.
    pub before: DocHistoryCheckpoint,
    /// Native checkpoint after applying it; unchanged for no-op.
    pub after: DocHistoryCheckpoint,
}
/// Pure review transition results describing accepted, committed and discarded
/// identities plus the checkpoint left visible. The existing native preview
/// controller owns content and Undo; consumers may update sidecars from this data.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DocReviewDecision {
    /// Newly accepted independent verdicts, excluding earlier accepted turns.
    pub accepted: Vec<DocReviewId>,
    /// Accepted contiguous prefix ready for the existing native history.
    pub committed: Vec<DocReviewId>,
    /// Rejected turn and all discarded dependents, including accepted ones.
    pub discarded: Vec<DocReviewId>,
    /// Native content/sidecar checkpoint left visible by the operation.
    pub checkpoint: DocHistoryCheckpoint,
}
pub(super) struct ReviewTurn {
    pub(super) id: DocReviewId,
    pub(super) before: Rc<RichDocModel>,
    pub(super) before_checkpoint: DocHistoryCheckpoint,
    pub(super) status: DocReviewStatus,
}
impl DocPreview {
    /// Read live independent verdicts in original turn order. Committed prefix
    /// turns are retired; this is metadata, not another model/history.
    pub fn reviews(&self) -> Vec<DocReview> {
        self.reviews
            .iter()
            .map(|turn| DocReview {
                id: turn.id.clone(),
                status: turn.status,
            })
            .collect()
    }
    /// Append one atomic immutable turn. No-op/failed callbacks create no ID.
    /// Pending plus accepted-dependent checkpoints share the existing 100-step
    /// native budget; a full changing append refuses before publication.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a changing turn without its native before-checkpoint.
    pub fn append_review<R, E>(
        &mut self,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, E>,
    ) -> Result<DocTransactionOutcome<DocReviewAppend<R>>, DocPreviewError<E>> {
        self.mode(true).map_err(control)?;
        let before_checkpoint = self.checkpoint.clone();
        let expected = self.expected;
        let full = self.reviews.len() >= crate::undo_policy::DEFAULT_MAX_UNDO_STEPS;
        let original = self
            .original
            .as_ref()
            .filter(|model| self.reviews.is_empty() && model.version() == expected)
            .cloned();
        let source = self.model.clone();
        let mut before = None;
        let out = self.apply_update(|draft| {
            let value =
                f(draft).map_err(|e| DocPreviewError::Edit(DocTransactionError::Rejected(e)))?;
            if draft.version() != expected {
                if full {
                    return Err(DocPreviewError::ReviewLimit);
                }
                before = Some(if let Some(original) = original {
                    original
                } else {
                    let model = source
                        .try_borrow_untracked()
                        .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
                    if model.version() != expected {
                        return Err(DocPreviewError::Edit(DocTransactionError::StaleRevision {
                            expected,
                            actual: model.version(),
                        }));
                    }
                    Rc::new(model.clone())
                });
            }
            Ok(value)
        })?;
        let id = if out.changed {
            let id = DocReviewId(DocHistoryCheckpoint::new());
            self.checkpoint = id.checkpoint();
            self.reviews.push(ReviewTurn {
                id: id.clone(),
                before: before.expect("changed native review checkpoint"),
                before_checkpoint: before_checkpoint.clone(),
                status: DocReviewStatus::Pending,
            });
            Some(id)
        } else {
            None
        };
        Ok(DocTransactionOutcome {
            changed: out.changed,
            revision: out.revision,
            value: DocReviewAppend {
                id,
                value: out.value,
                before: before_checkpoint,
                after: self.checkpoint.clone(),
            },
        })
    }
    /// Native editor bridge: share a turn's before model with the ONE history.
    #[doc(hidden)]
    pub fn review_capture(
        &self,
        id: &DocReviewId,
        state: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> Option<DocHistorySnapshot> {
        let turn = self.reviews.iter().find(|turn| &turn.id == id)?;
        state.is_valid_in(&turn.before).then(|| {
            DocHistorySnapshot::capture_shared(
                turn.before.clone(),
                state,
                grid,
                Some(turn.before_checkpoint.clone()),
            )
        })
    }
    /// Accept one verdict without accepting older pending dependencies. Only a
    /// contiguous accepted prefix is retired/committed; current content stays.
    pub fn accept_review(
        &mut self,
        id: &DocReviewId,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.mode(true)?;
        self.validate()?;
        let index = self
            .reviews
            .iter()
            .position(|turn| &turn.id == id)
            .ok_or(DocPreviewError::UnknownReview)?;
        let changed = self.reviews[index].status != DocReviewStatus::Accepted;
        let accepted = if changed {
            self.reviews[index].status = DocReviewStatus::Accepted;
            vec![id.clone()]
        } else {
            Vec::new()
        };
        let count = self
            .reviews
            .iter()
            .take_while(|turn| turn.status == DocReviewStatus::Accepted)
            .count();
        let committed = self.reviews[..count]
            .iter()
            .map(|turn| turn.id.clone())
            .collect();
        if count > 0 {
            self.base_source = self.reviews[count - 1].id.checkpoint();
            self.base_checkpoint = if let Some(next) = self.reviews.get(count) {
                next.before_checkpoint.clone()
            } else {
                self.checkpoint.clone()
            };
            if let Some(next) = self.reviews.get(count) {
                self.original = Some(next.before.clone());
            }
            self.reviews.drain(..count);
            self.changed = !self.reviews.is_empty();
        }
        let value = DocReviewDecision {
            accepted,
            committed,
            discarded: Vec::new(),
            checkpoint: self.checkpoint.clone(),
        };
        if self.reviews.is_empty() {
            self.release();
        }
        Ok(DocTransactionOutcome {
            value,
            changed,
            revision: self.expected,
        })
    }
    /// Reject this checkpoint and every later dependent turn. Accepted later
    /// verdicts are discarded too; no arbitrary edit callback is replayed.
    pub fn reject_review(
        &mut self,
        id: &DocReviewId,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.mode(true)?;
        self.validate()?;
        let index = self
            .reviews
            .iter()
            .position(|turn| &turn.id == id)
            .ok_or(DocPreviewError::UnknownReview)?;
        let before = self.reviews[index].before.clone();
        let checkpoint = self.reviews[index].before_checkpoint.clone();
        {
            let mut model = self
                .model
                .inner
                .model
                .try_borrow_mut()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            model.restore(&before);
            self.expected = model.version();
        }
        let discarded = self.reviews[index..]
            .iter()
            .map(|turn| turn.id.clone())
            .collect();
        self.reviews.truncate(index);
        self.checkpoint = checkpoint;
        self.changed = !self.reviews.is_empty();
        let restore = self.hooks.as_ref().map(|hooks| hooks.restored.clone());
        let value = DocReviewDecision {
            accepted: Vec::new(),
            committed: Vec::new(),
            discarded,
            checkpoint: self.checkpoint.clone(),
        };
        if self.reviews.is_empty() {
            self.release();
        }
        if let Some(restore) = restore {
            restore();
        }
        self.model.publish();
        Ok(DocTransactionOutcome {
            value,
            changed: true,
            revision: self.expected,
        })
    }
    /// Accept all remaining turns as one native interval. Previously committed
    /// prefix history remains separate; already accepted dependencies stay data.
    pub fn accept_all(
        &mut self,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.validate()?;
        let value = DocReviewDecision {
            accepted: self
                .reviews
                .iter()
                .filter(|t| t.status == DocReviewStatus::Pending)
                .map(|t| t.id.clone())
                .collect(),
            committed: self.reviews.iter().map(|t| t.id.clone()).collect(),
            discarded: Vec::new(),
            checkpoint: self.checkpoint.clone(),
        };
        let out = DocTransactionOutcome {
            value,
            changed: self.changed,
            revision: self.expected,
        };
        self.release();
        Ok(out)
    }
    /// Reject the remaining interval back to its committed prefix, retaining
    /// the native lease on temporary Borrowed refusal for a later retry.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a live preview without its original model.
    pub fn reject_all(
        &mut self,
    ) -> Result<DocTransactionOutcome<DocReviewDecision>, DocPreviewError> {
        self.validate()?;
        let changed = self.changed;
        if changed {
            let mut model = self
                .model
                .inner
                .model
                .try_borrow_mut()
                .map_err(|_| DocPreviewError::Edit(DocTransactionError::Borrowed))?;
            model.restore(self.original.as_ref().expect("live native preview"));
            self.expected = model.version();
        }
        let value = DocReviewDecision {
            accepted: Vec::new(),
            committed: Vec::new(),
            discarded: self.reviews.iter().map(|t| t.id.clone()).collect(),
            checkpoint: self.base_checkpoint.clone(),
        };
        self.checkpoint = self.base_checkpoint.clone();
        let restore = self.hooks.as_ref().map(|hooks| hooks.restored.clone());
        self.release();
        if changed {
            if let Some(restore) = restore {
                restore();
            }
            self.model.publish();
        }
        Ok(DocTransactionOutcome {
            value,
            changed,
            revision: self.model.revision(),
        })
    }
}
