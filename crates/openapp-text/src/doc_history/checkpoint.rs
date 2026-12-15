//! Opaque sidecar keys on the existing native history; no model or clock owner.
use super::*;
use std::{
    hash::{Hash, Hasher},
    rc::Rc,
};
/// Identity of a native content/history checkpoint, restored with Undo/Redo.
/// Apps may key sidecar data by this value. It retains no document, snapshot,
/// payload or history, and is not a model revision or a serialized address.
#[derive(Clone)]
pub struct DocHistoryCheckpoint(Rc<()>);
impl DocHistoryCheckpoint {
    pub(crate) fn new() -> Self {
        Self(Rc::new(()))
    }
}
impl PartialEq for DocHistoryCheckpoint {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for DocHistoryCheckpoint {}
impl Hash for DocHistoryCheckpoint {
    fn hash<H: Hasher>(&self, h: &mut H) {
        Rc::as_ptr(&self.0).hash(h);
    }
}
impl std::fmt::Debug for DocHistoryCheckpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DocHistoryCheckpoint(..)")
    }
}
openapp_geo::reflexive_eq!(DocHistoryCheckpoint);
impl DocHistory {
    /// Discard Undo/Redo and staged review steps without changing the current
    /// content checkpoint or capacity. A writer handoff uses this operation;
    /// the existing external-source observer creates a fresh history when the
    /// visible source itself changes outside this view.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.preview = None;
        self.policy.break_run();
    }

    /// Current native content checkpoint. Selection/pending-only changes and
    /// no-op edits do not change it. Undo/Redo restore the same identity.
    pub fn checkpoint(&self) -> DocHistoryCheckpoint {
        self.checkpoint.clone()
    }
    /// Reachable native checkpoint identities for bounded sidecar retention.
    /// Current state, both existing stacks and a staged preview participate.
    /// These tokens retain no captured model or payload.
    pub fn checkpoints(&self) -> Vec<DocHistoryCheckpoint> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        let mut add = |key: &DocHistoryCheckpoint| {
            if seen.insert(key.clone()) {
                out.push(key.clone());
            }
        };
        add(&self.checkpoint);
        for snapshot in self.undo_stack.iter().chain(&self.redo_stack) {
            if let Some(key) = &snapshot.checkpoint {
                add(key);
            }
            for (_, source) in &snapshot.review_sources {
                if let Some(key) = &source.checkpoint {
                    add(key);
                }
            }
        }
        if let Some((_, before, after, _)) = &self.preview {
            if let Some(key) = &before.checkpoint {
                add(key);
            }
            add(after);
        }
        out
    }
    /// Native preview bridge: capture the same model/session/grid with this
    /// checkpoint, before publishing a visible unrecorded preview.
    #[doc(hidden)]
    pub fn capture_for_review(
        &self,
        model: &RichDocModel,
        state: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> DocHistorySnapshot {
        let mut snapshot = Self::capture_grid(model, state, grid);
        snapshot.checkpoint = Some(self.checkpoint.clone());
        snapshot
    }
    /// Native controller bridge: commit the visible checkpoint as one existing
    /// Structural step, preserving its opaque sidecar identity. This is not a
    /// setter for the editor's stacks, model or session.
    #[doc(hidden)]
    pub fn record_review_capture(
        &mut self,
        before: DocHistorySnapshot,
        after: DocHistoryCheckpoint,
    ) {
        self.preview = None;
        self.record_checkpoint(SnapshotSource::Structural, after, || before);
    }
    /// Native review bridge: one ordinary formatting step, without promoting
    /// pending reviews. Alternatives share the existing immutable source captures
    /// and are provenance on this SAME undo snapshot, not another history.
    #[doc(hidden)]
    pub fn record_review_format(
        &mut self,
        mut before: DocHistorySnapshot,
        sources: Vec<(DocHistoryCheckpoint, DocHistorySnapshot)>,
        after: DocHistoryCheckpoint,
    ) {
        before.checkpoint = Some(self.checkpoint.clone());
        before.review_sources = sources;
        self.preview = None;
        self.record_checkpoint(SnapshotSource::Structural, after, || before);
    }
    /// Commit a review interval before formatting steps that depended on it.
    ///
    /// # Panics
    ///
    /// If the review source carries no native checkpoint, or `before` no longer rebinds to the before-turn session.
    #[doc(hidden)]
    pub fn commit_review_interval(
        &mut self,
        before: DocHistorySnapshot,
        after: DocHistoryCheckpoint,
        source: &DocHistoryCheckpoint,
    ) {
        self.preview = None;
        if let Some((index, original)) =
            self.undo_stack
                .iter()
                .enumerate()
                .find_map(|(index, snapshot)| {
                    snapshot
                        .review_sources
                        .iter()
                        .find(|(key, _)| key == source)
                        .map(|(_, source)| (index, source.clone()))
                })
        {
            let key = original
                .checkpoint
                .clone()
                .expect("native review source checkpoint");
            let original = before
                .rebind(original.model.clone(), key)
                .expect("formatting retains the before-turn session");
            self.redo_stack.clear();
            self.undo_stack.insert(index, original);
            self.policy.cap(&mut self.undo_stack);
            self.policy.break_run();
        } else {
            self.record_review_capture(before, after);
        }
    }
    /// Native review bridge: retire source alternatives whose verdict is final.
    /// These Rc captures/sidecar keys are reachable only while their SAME native
    /// interval can still reject them; normal Undo snapshots remain unchanged.
    #[doc(hidden)]
    pub fn retain_review_sources(&mut self, retained: &[DocHistoryCheckpoint]) {
        for snapshot in self.undo_stack.iter_mut().chain(&mut self.redo_stack) {
            snapshot
                .review_sources
                .retain(|(key, _)| retained.contains(key));
        }
    }
    /// Rebase only live interval snapshots to a rejected source; earlier user
    /// history is untouched and no rejected text remains reachable via Redo.
    #[doc(hidden)]
    pub fn reject_review_source(
        &mut self,
        source: &DocHistoryCheckpoint,
        checkpoint: DocHistoryCheckpoint,
    ) {
        let mut rebased = false;
        for snapshot in &mut self.undo_stack {
            if let Some((_, original)) = snapshot
                .review_sources
                .iter()
                .find(|(key, _)| key == source)
            {
                rebased = true;
                let mut original = original.clone();
                original.review_sources = std::mem::take(&mut snapshot.review_sources);
                *snapshot = original;
            }
        }
        if rebased {
            self.redo_stack.clear();
            self.policy.break_run();
        }
        self.preview = None;
        self.checkpoint = checkpoint;
    }
    pub(super) fn record_checkpoint(
        &mut self,
        source: SnapshotSource,
        after: DocHistoryCheckpoint,
        capture: impl FnOnce() -> DocHistorySnapshot,
    ) {
        self.redo_stack.clear();
        if self.policy.note_edit(source == SnapshotSource::Text) == StepDecision::NewStep {
            let mut snapshot = capture();
            if snapshot.checkpoint.is_none() {
                snapshot.checkpoint = Some(self.checkpoint.clone());
            }
            self.undo_stack.push(snapshot);
            self.policy.cap(&mut self.undo_stack);
        }
        self.checkpoint = after;
    }
}
