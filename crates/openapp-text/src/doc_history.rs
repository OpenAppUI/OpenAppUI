//! # Document undo history — snapshot stacks with typing coalescence
//!
//! [`DocHistory`] is the undo/redo half of the RichDocArea tier,
//! adopting the document-editor lineage's proven shape (deep snapshot
//! per step + caret, two stacks, capped) with one framework change:
//! typing coalescence is **run-based and deterministic**, not
//! wall-clock-debounced. A [`SnapshotSource::Text`] snapshot is skipped
//! while a text run is live; anything else — a structural snapshot, an
//! undo/redo, or an explicit [`DocHistory::break_run`] (caret moves,
//! clicks) — ends the run. "Undo removes the whole typing run since the
//! last non-typing action" is the observable behavior, and headless
//! tests can pin it without clock control.
//!
//! Restores go through [`crate::RichDocModel::restore`], whose version
//! re-stamping keeps `(BlockId, version)` layout-cache keys globally
//! unique across undo (see its rustdoc for why plain assignment would
//! serve stale shapes).

use crate::caret::Affinity;
use crate::rich_doc::{DocAddress, DocCaret, DocSelection, ResolvedDocAddress, RichDocModel};
use crate::undo_policy::{StepDecision, UndoRunPolicy};
use std::rc::Rc;
mod checkpoint;
pub use checkpoint::DocHistoryCheckpoint;
mod grid;
pub use grid::DocGridSelection;

/// What kind of edit a [`DocHistory::snapshot`] precedes — the coalescence
/// key of the undo stack. A [`Self::Structural`] snapshot is always recorded
/// as its own undo step, while consecutive [`Self::Text`] snapshots coalesce
/// into one step for as long as the typing run stays live (broken by
/// [`DocHistory::break_run`] or any structural snapshot), so undo rewinds a
/// whole burst of typing rather than one keystroke at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SnapshotSource {
    /// Structural change (Enter, Backspace/Delete, paste, cut,
    /// formatting) — always recorded.
    Structural,
    /// Plain typing — coalesced while the text run is live.
    Text,
}

/// An owned document snapshot and addressed editing state for one native
/// Undo/Redo step. Restoring the snapshot recovers its body or cell selection
/// and body return address through the same document history.
#[derive(Debug, Clone)]
pub struct DocHistorySnapshot {
    model: Rc<RichDocModel>,
    state: DocEditState,
    grid: Option<DocGridSelection>,
    checkpoint: Option<DocHistoryCheckpoint>,
    review_sources: Vec<(DocHistoryCheckpoint, DocHistorySnapshot)>,
}

impl DocHistorySnapshot {
    pub(crate) fn capture_shared(
        model: Rc<RichDocModel>,
        state: DocEditState,
        grid: Option<DocGridSelection>,
        checkpoint: Option<DocHistoryCheckpoint>,
    ) -> Self {
        let grid = grid.filter(|grid| grid.is_valid_in(&model));
        Self {
            model,
            state,
            grid,
            checkpoint,
            review_sources: Vec::new(),
        }
    }

    pub(crate) fn rebind(
        &self,
        model: Rc<RichDocModel>,
        key: DocHistoryCheckpoint,
    ) -> Option<Self> {
        self.state
            .is_valid_in(&model)
            .then(|| Self::capture_shared(model, self.state, self.grid.clone(), Some(key)))
    }
    /// Native formatting bridge: project the command's current selection into
    /// this existing source capture; source Rc and history identity stay shared.
    #[doc(hidden)]
    pub fn for_review_format(
        &self,
        visible: &RichDocModel,
        mut state: DocEditState,
    ) -> Option<Self> {
        state.selection = visible.project_review_range(&self.model, state.selection)?;
        if !state.is_valid_in(&self.model) {
            state.body_return = self.state.body_return;
        }
        state.is_valid_in(&self.model).then(|| {
            Self::capture_shared(
                self.model.clone(),
                state,
                self.grid.clone(),
                self.checkpoint.clone(),
            )
        })
    }
    /// Native review bridge: opaque source checkpoint of this capture.
    #[doc(hidden)]
    pub fn source_checkpoint(&self) -> Option<DocHistoryCheckpoint> {
        self.checkpoint.clone()
    }

    /// Native input bridge: insertion style in this immutable source capture.
    #[doc(hidden)]
    pub fn insertion_style(&self, address: DocAddress) -> Option<crate::RichStyle> {
        self.model
            .run_format(DocSelection {
                caret: address,
                anchor: None,
            })?
            .insertion_style()
            .cloned()
    }

    /// Stored native Active-boundary context at an exact immutable address.
    /// Pending preview can resolve inheritance against this capture without
    /// changing its source Rc, history checkpoint, selection or live model.
    pub fn insertion_format(&self, address: DocAddress) -> Option<crate::DocFormat> {
        self.model.insertion_format(address)
    }

    /// Whether a review selection can be retained exactly after rejecting the
    /// preview. No offsets, identities or story boundaries are guessed.
    #[doc(hidden)]
    pub fn contains_edit_state(&self, state: DocEditState) -> bool {
        state.is_valid_in(&self.model)
    }
}

/// The addressed text selection and body insertion address returned to after
/// editing a cell. Native history captures this state with document content so
/// Undo/Redo restores the editing context as well as the selected bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocEditState {
    /// One active body, original-cell or shared-region text selection.
    pub selection: DocSelection,
    /// Body insertion point to return to when leaving another native text story.
    pub body_return: DocAddress,
    /// Selected structural block in the same native session/history. The text
    /// selection remains parked in the body while this stable ID is active.
    pub selected_atomic: Option<crate::BlockId>,
    /// Physical copy for a Region selection, captured by this same history.
    /// Body/cell selections clear it; logical Region selection may have no hint.
    pub region_occurrence: Option<crate::RegionOccurrenceHint>,
}

impl DocEditState {
    /// An edit state with `selection` active and `body_return` as the body insertion point, with no selected structural block and no region occurrence hint.
    pub fn new(selection: DocSelection, body_return: DocAddress) -> Self {
        Self {
            selection,
            body_return,
            selected_atomic: None,
            region_occurrence: None,
        }
    }

    /// This value with [`Self::selection`] set to `selection`.
    #[must_use]
    pub fn with_selection(mut self, selection: DocSelection) -> Self {
        self.selection = selection;
        self
    }

    /// This value with [`Self::body_return`] set to `body_return`.
    #[must_use]
    pub fn with_body_return(mut self, body_return: DocAddress) -> Self {
        self.body_return = body_return;
        self
    }

    /// This value with [`Self::selected_atomic`] set to `selected_atomic`.
    #[must_use]
    pub fn with_selected_atomic(mut self, selected_atomic: Option<crate::BlockId>) -> Self {
        self.selected_atomic = selected_atomic;
        self
    }

    /// This value with [`Self::region_occurrence`] set to `region_occurrence`.
    #[must_use]
    pub fn with_region_occurrence(
        mut self,
        region_occurrence: Option<crate::RegionOccurrenceHint>,
    ) -> Self {
        self.region_occurrence = region_occurrence;
        self
    }
}

impl DocEditState {
    fn body(model: &RichDocModel, caret: DocCaret) -> Self {
        let caret = model
            .address_of(ResolvedDocAddress::Document {
                caret: model.clamp(caret),
                affinity: Affinity::Downstream,
            })
            .expect("clamped body paragraph");
        Self {
            selection: DocSelection {
                caret,
                anchor: None,
            },
            body_return: caret,
            selected_atomic: None,
            region_occurrence: None,
        }
    }

    fn body_caret(self, model: &RichDocModel) -> DocCaret {
        match model.resolve_address(self.selection.caret) {
            Some(ResolvedDocAddress::Document { caret, .. }) => caret,
            _ => match model.resolve_address(self.body_return) {
                Some(ResolvedDocAddress::Document { caret, .. }) => caret,
                _ => model.clamp(DocCaret::start()),
            },
        }
    }
}

/// Undo/redo stacks over [`RichDocModel`] snapshots.
///
/// Protocol: call [`Self::snapshot`] with the CURRENT (pre-edit) state
/// immediately before every model mutation; call [`Self::break_run`]
/// on non-editing caret movement so the next typed character starts a
/// fresh undo step.
#[derive(Clone)]
pub struct DocHistory {
    undo_stack: Vec<DocHistorySnapshot>,
    redo_stack: Vec<DocHistorySnapshot>,
    /// The shared coalescing + capacity policy. Owns the cap
    /// and the live-typing-run flag; the same object backs `EditHistory`
    /// and `StyledString`.
    policy: UndoRunPolicy,
    // One unrecorded visible preview capture, promoted into these same stacks
    // only when the next native edit is based on its exact revision.
    preview: Option<(
        u64,
        Box<DocHistorySnapshot>,
        DocHistoryCheckpoint,
        DocHistoryCheckpoint,
    )>,
    checkpoint: DocHistoryCheckpoint,
    external_revision: Option<u64>,
    document_saved:
        std::rc::Rc<std::cell::OnceCell<openapp_signals::Signal<Option<DocHistoryCheckpoint>>>>,
}

impl DocHistory {
    /// Retire stale undo entries after an unrecorded external write, once per
    /// shared-source revision. Preserve the one saved-baseline owner.
    #[doc(hidden)]
    pub fn invalidate_external(&mut self, revision: u64) {
        if self.external_revision == Some(revision) {
            return;
        }
        self.clear();
        self.checkpoint = DocHistoryCheckpoint::new();
        self.external_revision = Some(revision);
    }
    /// Saved content identity shared by all native document views/adapters.
    /// Historical clones preserve this owner; undo/redo never restore an old
    /// saved baseline alongside the content they restore.
    #[doc(hidden)]
    pub fn document_saved_signal(
        &self,
    ) -> openapp_signals::ReadSignal<Option<DocHistoryCheckpoint>> {
        self.document_saved_cell().read_only()
    }
    /// Record the saved content identity (`None`: no saved state matches).
    #[doc(hidden)]
    pub fn set_document_saved(&self, saved: Option<DocHistoryCheckpoint>) {
        self.document_saved_cell().set(saved);
    }
    fn document_saved_cell(&self) -> &openapp_signals::Signal<Option<DocHistoryCheckpoint>> {
        self.document_saved.get_or_init(|| {
            openapp_signals::Signal::new_shared_payload(Some(self.checkpoint.clone()))
        })
    }

    /// Default-capped history (100 steps, the document-editor lineage's
    /// cap — now the shared `crate::undo_policy::DEFAULT_MAX_UNDO_STEPS`).
    pub fn new() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            policy: UndoRunPolicy::new(),
            preview: None,
            checkpoint: DocHistoryCheckpoint::new(),
            external_revision: None,
            document_saved: std::rc::Rc::new(std::cell::OnceCell::new()),
        }
    }

    /// History capped to `max_stack` steps (oldest dropped first).
    pub fn with_capacity(max_stack: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            policy: UndoRunPolicy::with_capacity(max_stack),
            preview: None,
            checkpoint: DocHistoryCheckpoint::new(),
            external_revision: None,
            document_saved: std::rc::Rc::new(std::cell::OnceCell::new()),
        }
    }

    /// Record the CURRENT (pre-edit) state. `Text` snapshots coalesce
    /// while a text run is live; `Structural` always records and ends
    /// the run. Any snapshot clears the redo stack.
    pub fn snapshot(&mut self, model: &RichDocModel, caret: DocCaret, source: SnapshotSource) {
        self.snapshot_state(model, DocEditState::body(model, caret), source);
    }

    /// Capture the pre-edit document and its addressed session for a lazy native
    /// edit bracket. The returned value is recorded into this history's stacks,
    /// never a separate cell or gesture history.
    pub fn capture(model: &RichDocModel, state: DocEditState) -> DocHistorySnapshot {
        Self::capture_grid(model, state, None)
    }

    /// Capture text/session plus the existing orthogonal grid selection in this
    /// same native history. Invalid or missing table endpoints are not retained.
    #[doc(hidden)]
    pub fn capture_grid(
        model: &RichDocModel,
        state: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> DocHistorySnapshot {
        DocHistorySnapshot::capture_shared(Rc::new(model.clone()), state, grid, None)
    }

    /// Record an owned capture when a lazy edit bracket first actually mutates.
    pub fn record_capture(&mut self, snapshot: DocHistorySnapshot, source: SnapshotSource) {
        self.promote_preview(snapshot.model.version());
        self.record_checkpoint(source, DocHistoryCheckpoint::new(), || snapshot);
    }

    /// Record content and the one active addressed session. Coalesced typing
    /// skips the deep capture, exactly as the legacy body-only snapshot did.
    pub fn snapshot_state(
        &mut self,
        model: &RichDocModel,
        state: DocEditState,
        source: SnapshotSource,
    ) {
        self.promote_preview(model.version());
        self.record_checkpoint(source, DocHistoryCheckpoint::new(), || {
            Self::capture(model, state)
        });
    }

    /// Native preview bridge: retain one lazy original capture without changing
    /// Undo/Redo or the current typing run. A later ordinary edit records it as
    /// a Structural step before recording its own pre-edit snapshot.
    #[doc(hidden)]
    pub fn stage_preview(&mut self, before: DocHistorySnapshot, revision: u64) {
        self.stage_review_preview(before, revision, DocHistoryCheckpoint::new());
    }

    /// Native review bridge: retain the known visible after-checkpoint while
    /// the SAME lazy capture owns ordinary-edit promotion into this history.
    #[doc(hidden)]
    pub fn stage_review_preview(
        &mut self,
        before: DocHistorySnapshot,
        revision: u64,
        after: DocHistoryCheckpoint,
    ) {
        let source = self
            .preview
            .as_ref()
            .map(|(_, _, _, source)| source.clone())
            .or_else(|| before.checkpoint.clone())
            .unwrap_or_else(|| self.checkpoint.clone());
        self.stage_review_preview_from(before, revision, after, source);
    }
    /// Native composition bridge: retain stable interval provenance while
    /// formatting creates new content checkpoints for the same pending source.
    #[doc(hidden)]
    pub fn stage_review_preview_from(
        &mut self,
        mut before: DocHistorySnapshot,
        revision: u64,
        after: DocHistoryCheckpoint,
        source: DocHistoryCheckpoint,
    ) {
        if before.checkpoint.is_none() {
            before.checkpoint = Some(self.checkpoint.clone());
        }
        self.preview = Some((revision, Box::new(before), after.clone(), source));
        self.checkpoint = after;
    }

    /// Keep a previous visible preview before a new preview starts. A different
    /// authoritative revision discards this lazy capture rather than rebasing it.
    #[doc(hidden)]
    pub fn promote_preview(&mut self, revision: u64) {
        let Some((expected, before, after, source)) = self.preview.take() else {
            return;
        };
        if expected == revision {
            self.commit_review_interval(*before, after, &source);
        }
        self.retain_review_sources(&[]);
    }

    /// Explicit Accept records the same capture once, without lazy duplication.
    #[doc(hidden)]
    pub fn clear_preview(&mut self, revision: u64) {
        if self
            .preview
            .as_ref()
            .is_some_and(|(expected, _, _, _)| *expected == revision)
        {
            self.preview = None;
        }
    }

    /// End the live typing run (caret moves, clicks, focus changes):
    /// the next `Text` snapshot starts a fresh undo step.
    pub fn break_run(&mut self) {
        self.policy.break_run();
    }

    /// Undo: restore the top undo snapshot into `model`, pushing the
    /// current state onto the redo stack. Returns the caret to restore,
    /// `None` when there is nothing to undo.
    pub fn undo(&mut self, model: &mut RichDocModel, caret: DocCaret) -> Option<DocCaret> {
        let state = self.undo_state(model, DocEditState::body(model, caret))?;
        Some(state.body_caret(model))
    }

    /// Redo through the same native stack, projecting a restored cell session
    /// to its body-return caret for callers of the legacy body-only API.
    pub fn redo(&mut self, model: &mut RichDocModel, caret: DocCaret) -> Option<DocCaret> {
        let state = self.redo_state(model, DocEditState::body(model, caret))?;
        Some(state.body_caret(model))
    }

    /// Undo content and addressed session as one step. Model restoration retains
    /// identity high-water marks and restamps layout versions.
    pub fn undo_state(
        &mut self,
        model: &mut RichDocModel,
        current: DocEditState,
    ) -> Option<DocEditState> {
        self.undo_grid(model, current, None).map(|(state, _)| state)
    }
    /// Redo content and text/session through the same native history.
    pub fn redo_state(
        &mut self,
        model: &mut RichDocModel,
        current: DocEditState,
    ) -> Option<DocEditState> {
        self.redo_grid(model, current, None).map(|(state, _)| state)
    }
    /// Undo through the same stack, retaining the current grid for Redo.
    ///
    /// # Panics
    ///
    /// If the snapshot it restores was recorded without a native checkpoint.
    #[doc(hidden)]
    pub fn undo_grid(
        &mut self,
        model: &mut RichDocModel,
        current: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> Option<(DocEditState, Option<DocGridSelection>)> {
        // Ordinary Undo is an ordinary source change. Compose promotion into
        // this same history before removing a formatting step, so its pending
        // source remains a distinct prior step rather than swallowing user edits.
        if self.preview.as_ref().is_some_and(|(_, _, _, source)| {
            self.undo_stack
                .iter()
                .any(|snapshot| snapshot.review_sources.iter().any(|(key, _)| key == source))
        }) {
            self.promote_preview(model.version());
        }
        let snap = self.undo_stack.pop()?;
        self.preview = None;
        self.redo_stack
            .push(self.capture_for_review(model, current, grid));
        self.checkpoint = snap.checkpoint.clone().expect("recorded native checkpoint");
        model.restore(&snap.model);
        self.policy.note_restore();
        Some((snap.state, snap.grid))
    }
    /// Redo through the same stack, retaining the current grid for Undo.
    ///
    /// # Panics
    ///
    /// If the snapshot it restores was recorded without a native checkpoint.
    #[doc(hidden)]
    pub fn redo_grid(
        &mut self,
        model: &mut RichDocModel,
        current: DocEditState,
        grid: Option<DocGridSelection>,
    ) -> Option<(DocEditState, Option<DocGridSelection>)> {
        let snap = self.redo_stack.pop()?;
        self.preview = None;
        self.undo_stack
            .push(self.capture_for_review(model, current, grid));
        self.checkpoint = snap.checkpoint.clone().expect("recorded native checkpoint");
        model.restore(&snap.model);
        self.policy.note_restore();
        Some((snap.state, snap.grid))
    }

    /// Compare cloned checkpoints from this same managed document, including
    /// typing coalescence. Native snapshot revisions identify captured states;
    /// this is not semantic equality between independently constructed documents.
    #[doc(hidden)]
    pub fn matches_checkpoint(&self, other: &Self) -> bool {
        self.matches_history(other, false)
    }
    fn matches_history(&self, other: &Self, navigation: bool) -> bool {
        let same = |a: &[DocHistorySnapshot], b: &[DocHistorySnapshot]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| {
                    a.model.version() == b.model.version()
                        && a.state == b.state
                        && a.grid == b.grid
                        && a.checkpoint == b.checkpoint
                })
        };
        let preview = match (&self.preview, &other.preview) {
            (None, None) => true,
            (Some((a, x, p, s)), Some((b, y, q, t))) => {
                a == b
                    && p == q
                    && s == t
                    && x.model.version() == y.model.version()
                    && x.state == y.state
                    && x.grid == y.grid
                    && x.checkpoint == y.checkpoint
            }
            _ => false,
        };
        let (mut a, mut b) = (self.policy.clone(), other.policy.clone());
        if navigation {
            a.break_run();
            b.break_run();
        }
        self.checkpoint == other.checkpoint
            && preview
            && a == b
            && same(&self.undo_stack, &other.undo_stack)
            && same(&self.redo_stack, &other.redo_stack)
    }

    /// Explicit preview review allows the existing caret-navigation run break;
    /// every capture and both stacks must still match the expected checkpoint.
    #[doc(hidden)]
    pub fn matches_navigation_checkpoint(&self, other: &Self) -> bool {
        self.matches_history(other, true)
    }

    /// The most steps this history retains ([`Self::with_capacity`],
    /// [`Self::set_capacity`]; the default is 100).
    pub fn capacity(&self) -> usize {
        self.policy.max_steps()
    }

    /// Cap the history to `max_stack` steps (at least one), dropping the
    /// oldest undo and redo steps beyond it. The live typing run ends, so the
    /// next typed character opens a fresh step.
    pub fn set_capacity(&mut self, max_stack: usize) {
        self.policy = UndoRunPolicy::with_capacity(max_stack);
        self.policy.cap(&mut self.undo_stack);
        self.policy.cap(&mut self.redo_stack);
    }

    /// Steps available to undo.
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Steps available to redo.
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }
}

impl Default for DocHistory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod paragraph_history_checks;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caret::BytePos;
    use crate::rich_style::RichStyle;

    fn doc(paras: &[&str]) -> RichDocModel {
        let mut m = RichDocModel::new();
        for p in paras {
            m.push_paragraph(p, RichStyle::plain());
        }
        m
    }

    fn type_char(m: &mut RichDocModel, h: &mut DocHistory, at: DocCaret, c: &str) -> DocCaret {
        h.snapshot(m, at, SnapshotSource::Text);
        m.insert_text(at, c)
    }

    #[test]
    fn undo_redo_roundtrip_restores_text_and_caret() {
        let mut m = doc(&["hello"]);
        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(5),
        };
        h.snapshot(&m, at, SnapshotSource::Structural);
        let after = m.split_paragraph(at);

        let caret = h.undo(&mut m, after).expect("one step to undo");
        assert_eq!(m.full_text(), "hello");
        assert_eq!(caret, at, "undo restores the pre-edit caret");

        let caret = h.redo(&mut m, caret).expect("one step to redo");
        assert_eq!(m.full_text(), "hello\n");
        assert_eq!(caret, after, "redo restores the post-edit caret");
    }

    #[test]
    fn typing_run_coalesces_into_one_undo_step() {
        let mut m = doc(&[""]);
        let mut h = DocHistory::new();
        let mut at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        for c in ["a", "b", "c"] {
            at = type_char(&mut m, &mut h, at, c);
        }
        assert_eq!(m.full_text(), "abc");
        assert_eq!(h.undo_len(), 1, "a typing run is ONE undo step");
        h.undo(&mut m, at).unwrap();
        assert_eq!(m.full_text(), "", "one undo removes the whole run");
    }

    #[test]
    fn break_run_starts_a_fresh_step() {
        let mut m = doc(&[""]);
        let mut h = DocHistory::new();
        let mut at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        at = type_char(&mut m, &mut h, at, "ab");
        h.break_run();
        at = type_char(&mut m, &mut h, at, "cd");
        assert_eq!(h.undo_len(), 2);
        at = h.undo(&mut m, at).unwrap();
        assert_eq!(
            m.full_text(),
            "ab",
            "first undo removes the second run only"
        );
        let _ = h.undo(&mut m, at).unwrap();
        assert_eq!(m.full_text(), "");
    }

    #[test]
    fn structural_edit_ends_the_typing_run_and_new_edit_clears_redo() {
        let mut m = doc(&[""]);
        let mut h = DocHistory::new();
        let mut at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        at = type_char(&mut m, &mut h, at, "ab");
        h.snapshot(&m, at, SnapshotSource::Structural);
        at = m.split_paragraph(at);
        assert_eq!(h.undo_len(), 2, "structural snapshot always records");

        at = h.undo(&mut m, at).unwrap();
        assert_eq!(h.redo_len(), 1);
        // A fresh edit invalidates the redo branch.
        let _ = type_char(&mut m, &mut h, at, "x");
        assert_eq!(h.redo_len(), 0, "new edit clears redo");
    }

    #[test]
    fn restore_never_recycles_a_block_version_pair() {
        // The stale-layout-cache guard: across edit → undo → edit, no
        // (BlockId, version) pair may recur (the cache would serve the
        // first content for the second). Collect every pair the model
        // ever exposes and assert global uniqueness.
        let mut m = doc(&["seed"]);
        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(4),
        };
        h.snapshot(&m, at, SnapshotSource::Text);
        let after = m.insert_text(at, "X"); // seed -> seedX (v bump)
        let pre_undo: Vec<(u64, u64)> = m.blocks().map(|b| (b.id().raw(), b.version())).collect();
        let at2 = h.undo(&mut m, after).unwrap();
        // Post-undo content differs from pre-undo; versions must too.
        for b in m.blocks() {
            assert!(
                !pre_undo.contains(&(b.id().raw(), b.version())),
                "restored block re-stamped: {:?} must not recur",
                (b.id().raw(), b.version())
            );
        }
        // Edit again after undo — still no recurrence of any prior pair.
        h.snapshot(&m, at2, SnapshotSource::Text);
        m.insert_text(at2, "Y");
        for b in m.blocks() {
            assert!(
                !pre_undo.contains(&(b.id().raw(), b.version())),
                "post-undo edit must not re-mint a cached pair"
            );
        }
    }

    #[test]
    fn capacity_drops_oldest_step() {
        let mut m = doc(&[""]);
        let mut h = DocHistory::with_capacity(2);
        let mut at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        for c in ["a", "b", "c"] {
            at = type_char(&mut m, &mut h, at, c);
            h.break_run();
        }
        assert_eq!(h.undo_len(), 2, "capped at 2");
        at = h.undo(&mut m, at).unwrap();
        let _ = h.undo(&mut m, at).unwrap();
        assert_eq!(
            m.full_text(),
            "a",
            "the oldest step (empty doc) was dropped"
        );
    }

    // ── K2: undo must DEEP-capture table cell content ──────────────────────
    //
    // A `DocHistory` snapshot clones the whole `RichDocModel`; a table block's
    // cell store used to ride behind a SHARED `Rc<SparseGridModel>` (derived
    // `Clone` on `DocTable`), so a snapshot ALIASED live cell content and undo
    // could not restore a mutated cell. These witnesses pin the deep-capture.

    use crate::rich_doc::{CellParagraph, ParagraphProps, StyledParagraphCell};
    use crate::style::TextAlign;
    use crate::styled_model::StyledTextModel;
    use crate::styled_string::StyledString;
    use openapp_model::CellAddr;

    /// A doc whose block 1 is a `rows`×`cols` `DocBlock::Table` (block 0 is the
    /// seed paragraph, block 2 the trailing paragraph `insert_table_block`
    /// splices in).
    fn doc_with_table(rows: u32, cols: u32) -> RichDocModel {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), rows, cols);
        m
    }

    /// Overwrite table-block-1 cell `addr` with `cell` via the GR1 grid's
    /// `&self` interior-mutable `set_cell` (the widget-tier write path).
    fn set_cell(m: &RichDocModel, addr: CellAddr, cell: StyledParagraphCell) {
        m.block(1)
            .as_table()
            .expect("block 1 is a table")
            .grid()
            .set_cell(addr, cell);
    }

    /// Read table-block-1 cell `addr` back from the REAL grid.
    fn get_cell(m: &RichDocModel, addr: CellAddr) -> StyledParagraphCell {
        m.block(1)
            .as_table()
            .expect("block 1 is a table")
            .grid()
            .cell(addr)
            .unwrap_or_default()
    }

    #[test]
    fn undo_restores_table_cell_text_and_styles() {
        // RED at HEAD (Rc-aliased snapshot): a snapshot shares the live grid,
        // so mutating the cell to "after" also mutates the snapshot and undo
        // cannot recover the styled "before".
        let mut m = doc_with_table(1, 1);
        let addr = CellAddr::new(0, 0);
        let styled = RichStyle {
            bold: true,
            ..RichStyle::plain()
        };
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("before", styled.clone()),
        );

        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        h.snapshot(&m, at, SnapshotSource::Structural);

        // Live edit to a differently-styled "after".
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("after", RichStyle::plain()),
        );
        assert_eq!(
            get_cell(&m, addr).flat_text(),
            "after",
            "precondition: live edit applied"
        );

        h.undo(&mut m, at).expect("one step to undo");

        let cell = get_cell(&m, addr);
        assert_eq!(cell.flat_text(), "before", "undo restored the cell TEXT");
        assert_eq!(
            cell.paras[0].text.style_at(BytePos(0)),
            &styled,
            "undo restored the cell's RichStyle runs (bold), not the plain 'after' style"
        );
    }

    #[test]
    fn snapshots_are_independent_of_later_live_edits() {
        // RED at HEAD: every snapshot aliases the one live grid, so after the
        // "C" edit both prior snapshots read "C" and undo/redo cannot walk the
        // A→B→C history.
        let mut m = doc_with_table(1, 1);
        let addr = CellAddr::new(0, 0);
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        let mut h = DocHistory::new();

        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("A", RichStyle::plain()),
        );
        h.snapshot(&m, at, SnapshotSource::Structural); // captures "A"
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("B", RichStyle::plain()),
        );
        h.snapshot(&m, at, SnapshotSource::Structural); // captures "B"
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("C", RichStyle::plain()),
        );
        assert_eq!(get_cell(&m, addr).flat_text(), "C", "live state is C");

        h.undo(&mut m, at).expect("undo B");
        assert_eq!(get_cell(&m, addr).flat_text(), "B", "first undo → B");
        h.undo(&mut m, at).expect("undo A");
        assert_eq!(get_cell(&m, addr).flat_text(), "A", "second undo → A");
        h.redo(&mut m, at).expect("redo B");
        assert_eq!(get_cell(&m, addr).flat_text(), "B", "first redo → B");
        h.redo(&mut m, at).expect("redo C");
        assert_eq!(get_cell(&m, addr).flat_text(), "C", "second redo → C");
    }

    #[test]
    fn undo_roundtrips_multiparagraph_cell_with_per_paragraph_props() {
        // RED at HEAD: the multi-paragraph cell (K1) is aliased through the
        // shared grid, so collapsing it to one plain paragraph destroys the
        // snapshot too and undo cannot recover the two paragraphs + their props.
        let mut m = doc_with_table(1, 1);
        let addr = CellAddr::new(0, 0);
        let bold = RichStyle {
            bold: true,
            ..RichStyle::plain()
        };
        let multi = StyledParagraphCell {
            props: Default::default(),
            paras: vec![
                CellParagraph {
                    formatting: Default::default(),
                    props: ParagraphProps {
                        align: TextAlign::Center,
                        ..ParagraphProps::default()
                    },
                    text: StyledString::with_text("p0", RichStyle::plain()),
                },
                CellParagraph {
                    formatting: Default::default(),
                    props: ParagraphProps {
                        align: TextAlign::End,
                        ..ParagraphProps::default()
                    },
                    text: StyledString::with_text("p1", bold.clone()),
                },
            ],
        };
        set_cell(&m, addr, multi);

        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        h.snapshot(&m, at, SnapshotSource::Structural);

        // Live edit collapses the cell to a single plain paragraph.
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("wiped", RichStyle::plain()),
        );
        assert_eq!(
            get_cell(&m, addr).paras.len(),
            1,
            "precondition: collapsed to one paragraph"
        );

        h.undo(&mut m, at).expect("one step to undo");

        let cell = get_cell(&m, addr);
        assert_eq!(cell.paras.len(), 2, "undo restored BOTH paragraphs");
        assert_eq!(cell.paras[0].text.as_str(), "p0");
        assert_eq!(
            cell.paras[0].props.align,
            TextAlign::Center,
            "para 0 props intact"
        );
        assert_eq!(cell.paras[1].text.as_str(), "p1");
        assert_eq!(
            cell.paras[1].props.align,
            TextAlign::End,
            "para 1 props intact"
        );
        assert_eq!(
            cell.paras[1].text.style_at(BytePos(0)),
            &bold,
            "para 1 run style (bold) intact through undo"
        );
    }

    #[test]
    fn restore_with_table_keeps_block_version_pairs_unique() {
        // The (BlockId, version) layout-cache uniqueness contract still holds
        // when a table block is present: across a cell-edit → undo, no
        // (id, version) pair the model exposed pre-edit may recur post-undo
        // (restore re-stamps every block through `touch`).
        let mut m = doc_with_table(1, 1);
        let addr = CellAddr::new(0, 0);
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("v0", RichStyle::plain()),
        );

        let mut h = DocHistory::new();
        let at = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        h.snapshot(&m, at, SnapshotSource::Structural);

        let pre: Vec<(u64, u64)> = m.blocks().map(|b| (b.id().raw(), b.version())).collect();
        set_cell(
            &m,
            addr,
            StyledParagraphCell::with_text("v1", RichStyle::plain()),
        );
        h.undo(&mut m, at).expect("one step");

        for b in m.blocks() {
            assert!(
                !pre.contains(&(b.id().raw(), b.version())),
                "restored block re-stamped: {:?} must not recur",
                (b.id().raw(), b.version())
            );
        }
    }
}
