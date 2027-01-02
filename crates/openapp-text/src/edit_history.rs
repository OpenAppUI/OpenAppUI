//! [`EditHistory<M>`] — opt-in undo wrapper that promotes any
//! [`TextModel`] to an [`UndoableTextModel`].
//!
//! The text widgets require an [`UndoableTextModel`]; consumers wire
//! `EditHistory<GapBuffer>`. A bare [`GapBuffer`](crate::GapBuffer) has no
//! undo.
//!
//! # Capacity + typing-run coalescing
//!
//! The undo stack is capped at `crate::undo_policy::DEFAULT_MAX_UNDO_STEPS`
//! via the shared `UndoRunPolicy` that also backs `StyledString` and
//! `DocHistory` — the oldest step is dropped once the cap is exceeded, so a
//! multi-hour session no longer accumulates an arbitrarily-large stack. The
//! stress test `tests/phase2_text_engine_stress.rs` (20k mixed ops with
//! undo/redo intermixed) exercises the capped stack. Typing-run coalescing
//! (consecutive single-grapheme insertions collapse into one undo step) is
//! opt-in through [`EditHistory::set_coalesce_typing`] + the explicit
//! run-break rule [`EditHistory::break_run`]; it is OFF by default so the raw
//! `replace()` path stays per-edit (the seam gate `undo_depth()==3` after
//! three typed chars).
//!
//! # IME composition + undo (Pitfall #7)
//!
//! - `set_composition` delegates to the inner model without pushing to
//!   the undo stack (the composition is in-flight, not committed).
//! - `commit_composition` snapshots the pre-composition text, applies
//!   the commit on the inner model, and pushes a single-edit transaction
//!   recording the committed range. The contract: committed
//!   compositions are undoable; in-flight
//!   compositions are not.
//!
//! # Caret ownership in EditHistory
//!
//! Every `Transaction` stored in the undo / redo stacks carries two
//! [`CaretPos`] fields: `caret_before` (caret position at the moment the
//! transaction's first edit was about to apply) and `caret_after` (caret
//! position immediately after the last edit committed). This is the
//! **checkpoint model**: caret is captured at transaction boundaries —
//! NOT per-keystroke (intermediate caret positions within a multi-edit
//! transaction are NOT recorded) and NOT as a single anchor (the
//! transaction record itself is the per-action checkpoint).
//!
//! (The `Transaction` type stays private to this module; the load-
//! bearing public surface is `EditHistory::replace_with_caret` plus
//! the `UndoableTextModel::undo` / `::redo` return tuple shape.)
//!
//! **Surface:**
//! - [`EditHistory::replace_with_caret`] — apply a replace, record the
//!   transaction's `caret_before` (passed by caller) and `caret_after`
//!   (computed via [`TextModel::byte_to_caret_pos`]), return both byte-
//!   end-of-edit and the canonical `caret_after` for the caller to
//!   install on the widget's `Caret` signal.
//! - [`UndoableTextModel::undo`] — returns `Option<CaretPos>` where the
//!   `CaretPos` is the popped transaction's `caret_before`; widget body
//!   installs it via `caret.set_position(caret_before)`.
//! - [`UndoableTextModel::redo`] — returns `Option<CaretPos>` where the
//!   `CaretPos` is the popped transaction's `caret_after`.
//!
//! **The [`TextModel::replace`] forwarding impl on `EditHistory<M>` stays
//! callable** for non-caret-aware paths (test fixtures, programmatic
//! mutations without a paired `Caret` signal). It records the transaction
//! with `caret_before == caret_after == CaretPos(0)` (sentinel); callers
//! that consume `undo()`'s `Option<CaretPos>` from this path will receive
//! `CaretPos(0)`. Widget bodies that need the canonical caret-after MUST
//! call [`EditHistory::replace_with_caret`] instead.
//!
//! **Primary cursor vs auxiliary multi-cursors.** The returned
//! `caret_after` from [`EditHistory::replace_with_caret`] is the canonical
//! post-edit position for the **primary** cursor. Auxiliary multi-cursors
//! (added via `Caret::add_cursor`) continue to flow through
//! `Caret::notify_edit_at` for shift semantics; undo does not restore
//! auxiliary cursors.
//!
//! **Hard binding.** There is no per-widget opt-out, no feature
//! flag, no "small widget skips this" path. Every widget using
//! `EditHistory<M>` inherits caret-RESTORED on undo automatically.
//! This matches how modern text editors restore the caret on undo.

use crate::caret::{BytePos, CaretPos};
use crate::error::TextError;
use crate::grapheme::next_boundary;
use crate::model::{TextModel, UndoableTextModel};
use crate::undo_policy::{StepDecision, UndoRunPolicy};
use core::ops::Range;
use std::borrow::Cow;

/// Opt-in undo wrapper. Wrap any [`TextModel`] to gain
/// [`UndoableTextModel`] (undo / redo / transactions).
///
/// A bare [`GapBuffer`](crate::GapBuffer) has no undo; callers that need
/// undo wrap it in `EditHistory<GapBuffer>`.
///
/// The undo stack is capped (100 steps by default); the oldest step is
/// dropped once the cap is exceeded. See the module docs.
pub struct EditHistory<M: TextModel> {
    inner: M,
    /// Stack of completed transactions, oldest at index 0.
    undo_stack: Vec<Transaction>,
    /// Stack of redo transactions; cleared on any new edit (standard
    /// undo semantics).
    redo_stack: Vec<Transaction>,
    /// Currently-open transaction's edits, populated between
    /// `begin_transaction` and `commit_transaction`. `None` when no
    /// transaction is open and edits implicitly start a single-edit
    /// transaction (auto-committed at the next `replace` boundary).
    open_txn: Option<Transaction>,
    /// Nesting depth for `begin_transaction`. Innermost
    /// `commit_transaction` decrements; the outermost commit (depth →
    /// 0) promotes `open_txn` to the undo stack.
    nesting_depth: usize,
    /// Pre-composition text snapshot, captured when `set_composition`
    /// transitions from "no composition" to "composition active". The
    /// snapshot is used by `commit_composition` to record an undoable
    /// edit covering the entire composition session.
    pre_composition: Option<PreCompositionSnapshot>,
    /// Set when `replace` is called while a composition is active.
    /// This signals to `commit_composition` that an external `replace`
    /// has already pushed an Edit covering the commit text — so
    /// `commit_composition` MUST NOT push a second (potentially
    /// misaligned) Edit. The IME dispatcher's
    /// `ime_replace + ime_commit_composition` flow (see
    /// `crates/openapp-widget/src/runtime.rs::dispatch_ime_commit`)
    /// is the canonical caller of this pattern.
    ///
    /// Surfaced by a 10k-mixed-keystroke stress run on
    /// `EditHistory<GapBuffer>` against CJK / Hiragana / Hangul commit
    /// text whose byte length differs from the preedit length;
    /// reading the stale composition_range marker after `replace`
    /// has mutated content panics on `text_slice` non-boundary slice.
    /// Tracking the "external replace happened" event lets
    /// commit_composition skip the redundant push without probing
    /// boundary alignment.
    composition_replace_external: bool,
    /// The shared coalescing + capacity policy. Caps the undo
    /// stack (default [`crate::undo_policy::DEFAULT_MAX_UNDO_STEPS`]) and, when
    /// [`Self::set_coalesce_typing`] is on, folds consecutive single-grapheme
    /// insertions into one typing-run step. Default coalescing is OFF so the
    /// per-keystroke `replace()` undo contract every existing consumer relies
    /// on is preserved (the seam gate `undo_depth()==3` after three typed
    /// chars).
    policy: UndoRunPolicy,
    /// Whether single-grapheme insertions coalesce into one typing-run undo
    /// step (opt-in — see [`Self::set_coalesce_typing`]).
    coalesce_typing: bool,
}

/// Snapshot of the model state just before an IME composition session
/// began. Used to record a single undoable edit when the composition
/// commits.
///
/// Only the pre-composition `old_text` is needed for undo: the post-
/// commit byte range is read off `inner.composition_range()` at commit
/// time, and the composition's start position is the same as the
/// initial range's start (compositions cannot relocate mid-session).
struct PreCompositionSnapshot {
    /// Text the initial composition range covered before the
    /// composition began. Used as the `old_text` for the undoable
    /// edit pushed at commit time.
    old_text: String,
}

/// One logical user action — N edits that undo/redo as a unit, plus the
/// caret snapshot at action boundaries (the checkpoint model).
///
/// `caret_before` and `caret_after` are populated by
/// [`EditHistory::replace_with_caret`] and by [`EditHistory::commit_composition`]
/// when an IME commit lands. The forwarding [`TextModel::replace`] impl
/// (test-fixture / caret-unaware path) records both as
/// [`CaretPos(0)`](CaretPos) sentinels; widget bodies that need the
/// canonical post-edit caret call `replace_with_caret`.
#[derive(Clone, Debug)]
struct Transaction {
    edits: Vec<Edit>,
    /// CaretPos at the moment the first edit in this transaction was
    /// about to apply. Restored to the widget on [`UndoableTextModel::undo`].
    caret_before: CaretPos,
    /// CaretPos at the moment the last edit in this transaction
    /// committed. Restored to the widget on [`UndoableTextModel::redo`].
    caret_after: CaretPos,
}

#[derive(Clone, Debug)]
struct Edit {
    /// Byte range that was replaced.
    range: Range<usize>,
    /// New content that replaced it (used to redo).
    new_text: String,
    /// Old content that was replaced (used to undo).
    old_text: String,
}

impl<M: TextModel> EditHistory<M> {
    /// Wrap `inner` with an empty undo history.
    pub fn new(inner: M) -> Self {
        Self {
            inner,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            open_txn: None,
            nesting_depth: 0,
            pre_composition: None,
            composition_replace_external: false,
            policy: UndoRunPolicy::new(),
            coalesce_typing: false,
        }
    }

    // The registry finalizes IME input by replacing the entire marked range
    // and then committing. That replacement must undo to the original selected
    // text, not to the provisional preedit it happens to overwrite. Both
    // replacement entry points use the composition snapshot already owned here.
    fn replacement_undo_text(&self, range: &Range<BytePos>, replaced: &str) -> String {
        if !self.composition_replace_external
            && self.inner.composition_range() == Some(range.start.0..range.end.0)
            && let Some(snapshot) = &self.pre_composition
        {
            return snapshot.old_text.clone();
        }
        replaced.to_owned()
    }

    /// Whether a native transaction is still open and cannot be saved yet.
    pub fn has_open_transaction(&self) -> bool {
        self.nesting_depth != 0
    }

    /// Borrow the wrapped model.
    pub fn inner(&self) -> &M {
        &self.inner
    }

    /// Mutably borrow the wrapped model. Use sparingly — direct
    /// mutations bypass undo tracking.
    pub fn inner_mut(&mut self) -> &mut M {
        &mut self.inner
    }

    /// Project display-only text without creating an independent undo step.
    /// This is for presentation changes such as NumberField grouping. Document
    /// edits must use replace/replace_with_caret. A projection is folded into
    /// the nearest action so undo/redo still replay against the correct bytes.
    pub fn project_presentation(&mut self, text: &str) -> Result<BytePos, TextError> {
        let old = self.inner.full_text().into_owned();
        if old == text {
            return Ok(self.inner.len());
        }
        let end = self.inner.replace(BytePos(0)..self.inner.len(), text)?;
        let edit = Edit {
            range: 0..text.len(),
            new_text: text.to_owned(),
            old_text: old,
        };
        self.policy.break_run();
        if let Some(txn) = self
            .open_txn
            .as_mut()
            .filter(|txn| !txn.edits.is_empty())
            .or_else(|| self.undo_stack.last_mut())
        {
            txn.edits.push(edit);
        } else if let Some(txn) = self.redo_stack.last_mut() {
            // Redo begins at the projected baseline; restore its original bytes
            // within that action, retaining its inverse for the next undo.
            txn.edits.insert(
                0,
                Edit {
                    range: 0..edit.new_text.len(),
                    new_text: edit.new_text,
                    old_text: edit.old_text,
                },
            );
        }
        Ok(end)
    }

    /// Return ownership of the inner model, discarding the history.
    pub fn into_inner(self) -> M {
        self.inner
    }

    /// Number of recorded undoable transactions. Useful for tests +
    /// telemetry; not part of the [`UndoableTextModel`] contract.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redoable transactions. Useful for tests + telemetry.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Push an edit into the currently-open transaction, opening one
    /// implicitly if no `begin_transaction` is active.
    ///
    /// Each push carries the
    /// caret snapshot pair the caller computed for this edit. Inside an
    /// explicit transaction, `caret_before` of the FIRST push is the
    /// transaction's `caret_before`; subsequent pushes' `caret_before`
    /// values are discarded. `caret_after` of EACH push overrides the
    /// transaction's `caret_after` — the transaction's final
    /// `caret_after` is the LAST edit's `caret_after`, matching the
    /// "checkpoint at last commit" semantics.
    fn push_edit(&mut self, edit: Edit, caret_before: CaretPos, caret_after: CaretPos) {
        if self.open_txn.is_some() {
            // Inside an explicit transaction (depth ≥ 1) — append edit
            // and update `caret_after`. The transaction's `caret_before`
            // was set when the open transaction was constructed (at
            // `begin_transaction` time the caller didn't have caret
            // info; the first `push_edit` after begin populates it via
            // the `record_first_caret_before` branch below).
            if let Some(txn) = self.open_txn.as_mut() {
                if txn.edits.is_empty() {
                    // First edit inside this explicit transaction —
                    // adopt the caller's `caret_before` as the
                    // transaction's checkpoint.
                    txn.caret_before = caret_before;
                }
                txn.edits.push(edit);
                txn.caret_after = caret_after;
            }
        } else {
            // Implicit transaction. New edits clear the redo stack per
            // standard undo semantics.
            self.redo_stack.clear();
            // D4 / A4-08: the shared policy decides whether this edit opens a
            // new one-edit transaction or coalesces into the live typing run
            // (append to the run's open transaction). A single-grapheme pure
            // insertion is the coalescible unit; everything else is
            // structural. Coalescing is gated by `coalesce_typing` (default
            // OFF), so the default path is per-edit — the seam contract
            // (`undo_depth()==3` after three typed chars) is preserved.
            let typing = self.coalesce_typing
                && edit.old_text.is_empty()
                && !edit.new_text.is_empty()
                && !edit.new_text.contains(crate::is_hard_break)
                && next_boundary(&edit.new_text, 0) == edit.new_text.len();
            // A host can move its caret directly, without a key/pointer event.
            // Only adjacent insertions belong to the same typing run.
            if typing
                && self
                    .undo_stack
                    .last()
                    .and_then(|txn| txn.edits.last())
                    .is_some_and(|last| edit.range.start != last.range.start + last.new_text.len())
            {
                self.policy.break_run();
            }
            match self.policy.note_edit(typing) {
                StepDecision::Coalesce => {
                    if let Some(last) = self.undo_stack.last_mut() {
                        // Fold into the live run's transaction: append the
                        // edit and advance `caret_after` to the run's new end.
                        last.edits.push(edit);
                        last.caret_after = caret_after;
                    } else {
                        // Defensive: run marked live but stack empty.
                        self.undo_stack.push(Transaction {
                            edits: vec![edit],
                            caret_before,
                            caret_after,
                        });
                    }
                }
                StepDecision::NewStep => {
                    self.undo_stack.push(Transaction {
                        edits: vec![edit],
                        caret_before,
                        caret_after,
                    });
                    // D4 / A4-08: enforce the shared capacity cap.
                    self.policy.cap(&mut self.undo_stack);
                }
            }
        }
    }

    /// End the live typing run (caret move / click / focus change): the next
    /// single-grapheme insertion opens a fresh undo step. No-op unless
    /// typing-run coalescing is enabled. Mirrors [`crate::DocHistory::break_run`]
    /// and [`crate::StyledString::break_run`].
    pub fn break_run(&mut self) {
        self.policy.break_run();
    }

    /// Enable or disable typing-run coalescing. Default OFF: each
    /// implicit `replace()` is its own undo step (the historical per-keystroke
    /// contract the seam gates pin). When ON, consecutive single-grapheme
    /// insertions coalesce into one undo step until a structural edit, a
    /// [`Self::break_run`], or an undo/redo ends the run — matching
    /// [`crate::DocHistory`]'s `SnapshotSource::Text` coalescence. Explicit
    /// `begin_transaction`/`commit_transaction` brackets are unaffected.
    /// Turning it off also ends any live run.
    pub fn set_coalesce_typing(&mut self, on: bool) {
        self.coalesce_typing = on;
        if !on {
            self.policy.break_run();
        }
    }

    /// Caret-aware replace.
    ///
    /// Apply `with` over `range`, recording the resulting edit + the
    /// transaction's caret-before / caret-after pair for checkpoint-
    /// model undo / redo. Returns the post-edit byte offset (same shape
    /// as [`TextModel::replace`]) plus the canonical post-edit
    /// [`CaretPos`] the caller MUST install on the widget's `Caret`
    /// signal via `caret.set_position(...)`.
    ///
    /// **This is the caret-binding entry point.** Every widget body that
    /// mutates the model AND needs to keep the widget's `Caret` signal
    /// in sync MUST call this method, NOT [`TextModel::replace`].
    /// [`TextModel::replace`] remains callable for non-caret-aware
    /// flows (test fixtures, programmatic mutations without a paired
    /// `Caret` signal); those record a sentinel `CaretPos(0)` on
    /// undo / redo.
    ///
    /// **Caret-after computation.** The returned `caret_after` is
    /// computed as `byte_to_caret_pos(range.start + with.len())` —
    /// i.e., the USV count at the byte offset immediately past the
    /// inserted text. This is the canonical post-edit caret position
    /// for the PRIMARY cursor; auxiliary multi-cursor positions
    /// (`Caret::add_cursor`) still flow through `Caret::notify_edit_at`
    /// for shift semantics (undo does not restore auxiliary cursors).
    ///
    /// **Defensive clamp on `caret_before`.** If the caller passes a
    /// `CaretPos` past the pre-edit model's USV count (e.g., the widget
    /// body computed it from a stale snapshot), the recorded value is
    /// clamped to `[CaretPos(0), CaretPos(usv_count_of_pre_edit_model)]`
    /// so subsequent `undo()` returns a valid position. The clamp also
    /// applies to `caret_after`'s upper bound against the post-edit
    /// model's USV count.
    ///
    /// **Composition + replace.** Calling `replace_with_caret` while an
    /// IME composition is active sets the
    /// `composition_replace_external` flag (same shape as the trait
    /// `replace` impl); a subsequent `commit_composition` sees the flag
    /// set and skips the duplicate edit push (the replace already
    /// recorded the transaction).
    ///
    /// **Errors.** Same conditions as [`TextModel::replace`]:
    /// [`TextError::InvalidByteRange`] for malformed bounds. On error
    /// no transaction is pushed and the caret signal is not advanced.
    pub fn replace_with_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        caret_before: CaretPos,
    ) -> Result<(BytePos, CaretPos), TextError> {
        // Validate range bounds before any mutation. Mirrors the trait
        // impl's eager validation so caret-aware callers get the same
        // error surface.
        if range.start > range.end || range.end > self.inner.len() {
            return Err(TextError::InvalidByteRange);
        }
        // §3.5 char-boundary validation BEFORE any slicing. The bounds
        // check above only covers `start > end` / `end > len` — a
        // mid-codepoint endpoint would still slip through and panic the
        // `text_slice` snapshot below (`<GapBuffer as TextModel>::text_slice`
        // is `&self[..]`, which panics on a non-boundary offset). Validate
        // generically via `full_text().is_char_boundary(..)` (grapheme-
        // level `prev/next_boundary` would over-reject legal char ranges).
        // Snapshotting `old_text` off the same materialized `full` also
        // replaces the later panicking `text_slice(range)` snapshot.
        let full = self.inner.full_text();
        if !full.is_char_boundary(range.start.0) || !full.is_char_boundary(range.end.0) {
            return Err(TextError::InvalidByteRange);
        }
        let old_text = self.replacement_undo_text(&range, &full[range.start.0..range.end.0]);
        drop(full);

        // Clamp `caret_before` to the pre-edit model's USV count.
        let pre_usv_count = self.inner.byte_to_caret_pos(self.inner.len());
        let clamped_before = CaretPos(caret_before.0.min(pre_usv_count.0));

        // P2.11 ship-gate fold: track composition-active replace so
        // commit_composition skips the duplicate edit push.
        if self.inner.composition_range().is_some() {
            self.composition_replace_external = true;
        }
        let new_end = self.inner.replace(range.clone(), with)?;

        // Caret-after is the USV count at the byte offset immediately
        // past the inserted text. Use the post-edit model so the
        // conversion sees the new content. Clamp defensively.
        let post_usv_count = self.inner.byte_to_caret_pos(self.inner.len());
        let raw_caret_after = self.inner.byte_to_caret_pos(new_end);
        let clamped_after = CaretPos(raw_caret_after.0.min(post_usv_count.0));

        let edit = Edit {
            // Internal Edit storage keeps `Range<usize>` (raw byte
            // offsets); the public surface is `Range<BytePos>`. Extract
            // `.0` to drop into the internal record.
            range: range.start.0..(range.start.0 + with.len()),
            new_text: with.to_string(),
            old_text,
        };
        self.push_edit(edit, clamped_before, clamped_after);
        Ok((new_end, clamped_after))
    }
}

impl<M: TextModel> TextModel for EditHistory<M> {
    fn set_typing_edit(&mut self, typing: bool) -> bool {
        std::mem::replace(&mut self.coalesce_typing, typing)
    }

    fn break_typing_run(&mut self) {
        self.break_run();
    }

    fn len(&self) -> BytePos {
        self.inner.len()
    }

    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        self.inner.text_slice(range)
    }

    // ── G16-seam widget funnel ──────────────────────────────────────
    // The history OWNER's overrides of the defaulted `TextModel::try_*`
    // funnel (see the trait rustdoc): a widget generic over
    // `M: TextModel` reaches this history through these, with no
    // `EditHistory<Inner>` downcast.

    fn try_undo(&mut self) -> Option<CaretPos> {
        UndoableTextModel::undo(self)
    }

    fn try_redo(&mut self) -> Option<CaretPos> {
        UndoableTextModel::redo(self)
    }

    fn restored_splices(&self, undone: bool) -> Vec<(Range<usize>, usize)> {
        // Undo and redo leave their inverse on the other stack.
        let splice = |edit: &Edit| {
            let start = edit.range.start;
            (start..start + edit.old_text.len(), edit.range.len())
        };
        if undone {
            let edits = self.redo_stack.last().map(|txn| txn.edits.iter().rev());
            edits.into_iter().flatten().map(splice).collect()
        } else {
            let edits = self.undo_stack.last().map(|txn| txn.edits.iter());
            edits.into_iter().flatten().map(splice).collect()
        }
    }

    fn try_begin_transaction(&mut self) -> bool {
        UndoableTextModel::begin_transaction(self);
        true
    }

    fn try_commit_transaction(&mut self) -> bool {
        UndoableTextModel::commit_transaction(self);
        true
    }

    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
        // Validate by snapshotting the old content first; if the inner
        // `replace` returns Err the snapshot is discarded.
        //
        // Phase 3.1 D4 (SA64 closure): this is the caret-UNAWARE
        // forwarding path. Production widget bodies use
        // `EditHistory::replace_with_caret` (the inherent method on
        // `EditHistory<M>`) which captures the canonical caret
        // checkpoint pair. This trait impl records the transaction with
        // a sentinel `caret_before == caret_after == CaretPos(0)`;
        // callers consuming `undo()`'s `Option<CaretPos>` from this
        // path will receive `CaretPos(0)` (documented in the module
        // rustdoc). Test fixtures + programmatic mutations without a
        // paired `Caret` signal continue to use this trait surface.
        if range.start > range.end || range.end > self.inner.len() {
            return Err(TextError::InvalidByteRange);
        }
        // §3.5 char-boundary validation BEFORE any slicing. The bounds
        // check above only covers `start > end` / `end > len`; a
        // mid-codepoint endpoint would still slip through and panic the
        // `text_slice` snapshot below (`<GapBuffer as TextModel>::text_slice`
        // is `&self[..]`, which panics on a non-boundary offset). Validate
        // generically via `full_text().is_char_boundary(..)` (grapheme-
        // level `prev/next_boundary` would over-reject legal char ranges).
        // Snapshotting `old_text` off the same materialized `full` also
        // replaces the later panicking `text_slice(range)` snapshot.
        let full = self.inner.full_text();
        if !full.is_char_boundary(range.start.0) || !full.is_char_boundary(range.end.0) {
            return Err(TextError::InvalidByteRange);
        }
        let old_text = self.replacement_undo_text(&range, &full[range.start.0..range.end.0]);
        drop(full);
        // **P2.11 ship-gate fold (anti-pattern #7 atomicity).** Track
        // whether `replace` was invoked while a composition is active.
        // The IME dispatcher's commit flow
        // (`crates/openapp-widget/src/runtime.rs::dispatch_ime_commit`)
        // calls `ime_replace + ime_commit_composition` against this
        // model — the replace mutates content out from under the
        // composition_range marker, leaving stale bounds in the
        // marker that subsequent `commit_composition` would slice
        // against (panicking when commit-text byte-length differs
        // from preedit byte-length, e.g. 2-byte "ni" → 3-byte "你").
        // The flag below signals to `commit_composition` to skip the
        // stale-marker edit push (the replace already pushed an
        // Edit covering the commit text); regular `commit_composition`
        // calls (post pure `set_composition` runs without intervening
        // `replace`) leave the flag unset and push their record as
        // usual.
        if self.inner.composition_range().is_some() {
            self.composition_replace_external = true;
        }
        let new_end = self.inner.replace(range.clone(), with)?;
        let edit = Edit {
            // Internal Edit storage keeps `Range<usize>` (raw byte
            // offsets); the public surface is `Range<BytePos>`. Extract
            // `.0` to drop into the internal record.
            range: range.start.0..(range.start.0 + with.len()),
            new_text: with.to_string(),
            old_text,
        };
        // Phase 3.1 D4: caret-unaware path records sentinel zeros. See
        // module rustdoc for the rationale.
        self.push_edit(edit, CaretPos(0), CaretPos(0));
        Ok(new_end)
    }

    /// Caret-recording override (caret parity for the IME path):
    /// delegate to the inherent [`Self::replace_with_caret`] so the undo
    /// transaction carries the real `caret_before` instead of the trait
    /// `replace`'s sentinel `CaretPos(0)`. This is what lets undo/redo of an
    /// IME-committed edit restore the caret to the committed insertion point
    /// (the IME dispatcher reaches this model only as a `&mut dyn TextModel`,
    /// so it routes through `TextModel::replace_recording_caret` rather than
    /// naming `EditHistory` to call the inherent method).
    fn replace_recording_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        caret_before: CaretPos,
    ) -> Result<BytePos, TextError> {
        self.replace_with_caret(range, with, caret_before)
            .map(|(new_end, _caret_after)| new_end)
    }

    fn can_set_composition(&self, range: &Range<usize>, text: &str) -> bool {
        self.inner.can_set_composition(range, text)
    }

    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        // Capture the pre-composition snapshot the first time
        // composition becomes active (so commit_composition can build
        // an undoable record covering the entire session).
        if self.pre_composition.is_none() && self.inner.composition_range().is_none() {
            // Validate range bounds defensively before snapshotting; if
            // the range is malformed we still delegate so the inner
            // impl's invariants apply, but we don't capture a bad
            // snapshot.
            //
            // Phase 3.1 D2: `self.inner.len()` returns `BytePos`; compare
            // via `.0` to keep the byte-arithmetic local. The
            // `text_slice` call below takes `Range<BytePos>`; wrap the
            // local `usize` range via `BytePos(_)`.
            if range.start <= range.end && range.end <= self.inner.len().0 {
                let old_text = self
                    .inner
                    .text_slice(BytePos(range.start)..BytePos(range.end))
                    .into_owned();
                self.pre_composition = Some(PreCompositionSnapshot { old_text });
            }
        }
        self.inner.set_composition(range, text);
        // Composition is in-flight — do NOT push to undo stack.
    }

    fn commit_composition(&mut self) {
        // Read the inner's current composition range BEFORE delegating
        // commit (after commit, composition_range becomes None).
        let post_range = self.inner.composition_range();
        self.inner.commit_composition();
        // If there was an active composition AND we have a
        // pre-composition snapshot, push an undoable transaction.
        //
        // **Phase-2 ship-gate (P2.11) safety fold.** The IME dispatcher's
        // commit flow calls `ime_replace(token, comp_range, commit_text)`
        // BEFORE `ime_commit_composition`; the replace path mutates the
        // inner content (preedit "ni" → commit "你") AND pushes its own
        // Edit onto our undo stack. By the time `commit_composition`
        // fires, `post_range` (read from the still-set composition_range
        // marker) bounds the OLD preedit, not the new commit text — so
        // a `text_slice(post_range)` would slice mid-char (non-boundary)
        // when commit-text length differs from preedit length (e.g.
        // 2-byte preedit "ni" replaced by 3-byte "你"). Guard the slice
        // with `is_char_boundary` checks; on misaligned bounds, treat
        // the case as "replace was called externally — no commit-time
        // edit to push" and skip the second push (the prior `replace`
        // call already pushed its Edit). This closes the bug surfaced
        // by the P2.11 10k-mixed-keystroke ship-gate during CJK +
        // alternating-IME sequences.
        // **P2.11 ship-gate fold.** Read + clear the flag set by
        // `replace` when called during a composition. If set, the IME
        // dispatcher's `ime_replace` path already pushed an Edit
        // covering the commit text; the stale `post_range` marker is
        // now misaligned with the new content and slicing it would
        // panic. Skip the commit-time edit push in that case.
        let replace_was_external = std::mem::take(&mut self.composition_replace_external);
        if let (Some(snapshot), Some(range)) = (self.pre_composition.take(), post_range) {
            if !replace_was_external {
                // Pure-set_composition flow (no `replace` called between
                // first set_composition and commit_composition). The
                // `range` bounds are guaranteed aligned because the
                // String impl's `set_composition` body maintains
                // alignment (`replace_range` requires aligned bounds
                // and would have errored). Slice the committed text
                // and push the undo edit.
                //
                // Phase 3.1 D2: `range` is `Range<usize>` (the
                // composition_range trait surface is NOT in P3.1.1's flip
                // list per the spec). `self.inner.len()` returns
                // `BytePos`; the `text_slice` call takes `Range<BytePos>`.
                // Wrap/unwrap at the boundary.
                let new_text = if range.end <= self.inner.len().0 {
                    self.inner
                        .text_slice(BytePos(range.start)..BytePos(range.end))
                        .into_owned()
                } else {
                    String::new()
                };
                let edit = Edit {
                    range,
                    new_text,
                    old_text: snapshot.old_text,
                };
                // Phase 3.1 D4: composition-commit records sentinel
                // caret values on this path. The canonical caret-aware
                // composition-commit flow runs through the IME
                // dispatcher (runtime.rs::dispatch_ime_commit) which
                // calls `ime_replace` (a TextModel::replace forwarding
                // path) before this commit_composition fires; the
                // dispatcher's downstream `CaretView::set_position` writer
                // installs the post-commit caret directly on the
                // widget's Caret signal. The undo path for committed
                // compositions reverts model state via `undo()` and the
                // widget's body consumes the `Option<CaretPos>` —
                // CaretPos(0) here is the documented sentinel for
                // "caret unknown at composition-commit record time".
                //
                // **Open-transaction parity (Card D).** Route through
                // `push_edit` — the ONE path that respects an open explicit
                // transaction (`open_txn`) — instead of pushing DIRECTLY to
                // `self.undo_stack`. A direct push extracted a composition
                // committed BETWEEN `begin_transaction` and
                // `commit_transaction` into its OWN undo-stack entry, so the
                // enclosing transaction (a) failed to collapse the commit
                // into its single step and (b) left the surrounding edits'
                // byte ranges assuming an insertion that undo replayed in a
                // separate transaction — undo-to-exhaustion then hit a
                // mid-codepoint range (silently swallowed) and never restored
                // the seed. `push_edit` appends the composition-commit edit to
                // the open transaction (collapsing correctly), or — with no
                // transaction open — pushes it as its own single-edit
                // transaction AND clears the redo stack, exactly matching the
                // prior direct-push semantics for the un-bracketed case.
                self.push_edit(edit, CaretPos(0), CaretPos(0));
            }
            // If `replace_was_external`, do not push a duplicate Edit.
            // The replace path's own edit covers the commit text.
        } else {
            // No active composition or no snapshot — discard partial
            // state so a subsequent set_composition starts fresh.
            self.pre_composition = None;
        }
    }

    fn composition_range(&self) -> Option<Range<usize>> {
        self.inner.composition_range()
    }

    /// **The composition-ABORT override.** Cancelling a composition (Escape / focus-loss / empty
    /// preedit) restores the pre-composition buffer and records NO undoable
    /// edit — it is not a user edit.
    ///
    /// The [`TextModel::abort_composition`] default is best-effort for models
    /// with no snapshot: it drops the marked preedit (`replace(range, "")`).
    /// That is WRONG for `EditHistory` twice over:
    ///
    /// 1. **#15 DATA LOSS.** When composition-start replaced a SELECTION, the
    ///    preedit already overwrote the selected text, so deleting the preedit
    ///    leaves the buffer EMPTY rather than restored. `EditHistory` captured
    ///    the replaced text in `PreCompositionSnapshot` at
    ///    [`set_composition`](Self::set_composition) time — restore THAT over
    ///    the current marked range.
    /// 2. **#9 SPURIOUS UNDO.** Routing through [`Self::replace`] would push an
    ///    undoable Edit for the delete, and the next undo would resurrect the
    ///    discarded preedit as committed text. Restore via a DIRECT
    ///    `self.inner.replace` (the history-bypassing inner path — the same
    ///    one [`UndoableTextModel::undo`] uses to replay without re-recording)
    ///    so NOTHING lands on the undo stack.
    ///
    /// A no-op when no composition is active. With no snapshot (a malformed
    /// initial range never captured one) it drops the preedit best-effort —
    /// still without recording.
    fn abort_composition(&mut self) {
        // The preedit currently occupies the inner model's marked range;
        // read it before clearing the marker.
        let comp_range = self.inner.composition_range();
        // The text the composition replaced at start (a bare caret → ""; a
        // selection → the selected text). Consume the snapshot — the session
        // is over either way.
        let restore = self.pre_composition.take().map(|snap| snap.old_text);
        if let Some(range) = comp_range {
            let text = restore.as_deref().unwrap_or("");
            // DIRECT inner replace — NOT self.replace — so no Edit is pushed
            // onto the undo stack (a cancel is not a user edit, #9). The inner
            // range is char-boundary-aligned (it is the model's own marked
            // composition range); an Err would mean the inner model corrupted
            // its marker, so surface it loudly in debug rather than silently
            // leaving a stale preedit.
            let restore_result = self
                .inner
                .replace(BytePos(range.start)..BytePos(range.end), text);
            debug_assert!(
                restore_result.is_ok(),
                "EditHistory::abort_composition restored over a mis-aligned \
                 composition range (inner model marker invariant violated)"
            );
        }
        // Drop the marker + reset the composition-active-replace bookkeeping
        // (the cancel supersedes any in-flight replace tracking).
        self.inner.commit_composition();
        self.composition_replace_external = false;
    }

    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.prev_boundary(pos)
    }

    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.inner.next_boundary(pos)
    }

    fn version(&self) -> u64 {
        self.inner.version()
    }
}

impl<M: TextModel> UndoableTextModel for EditHistory<M> {
    fn begin_transaction(&mut self) {
        if self.nesting_depth == 0 {
            self.policy.break_run();
        }
        self.nesting_depth += 1;
        if self.open_txn.is_none() {
            // The transaction's `caret_before` / `caret_after` are
            // populated by the first `push_edit` call inside this
            // transaction (see [`EditHistory::push_edit`] rustdoc).
            // We seed both fields with `CaretPos(0)` sentinels; the
            // first edit's `caret_before` overrides the seed and each
            // subsequent edit's `caret_after` overrides the running
            // value. An empty transaction (no `replace_with_caret`
            // between begin + commit) never promotes to the undo
            // stack, so the seed value is never observed.
            self.open_txn = Some(Transaction {
                edits: Vec::new(),
                caret_before: CaretPos(0),
                caret_after: CaretPos(0),
            });
        }
        // Already-open at depth N>0: just bump nesting_depth.
    }

    fn commit_transaction(&mut self) {
        if self.nesting_depth == 0 {
            // No-op — defensive against extra commits.
            return;
        }
        self.nesting_depth -= 1;
        if self.nesting_depth == 0 {
            // Outermost commit — promote.
            self.policy.break_run();
            if let Some(txn) = self.open_txn.take() {
                if !txn.edits.is_empty() {
                    self.undo_stack.push(txn);
                    self.redo_stack.clear();
                    // D4 / A4-08: enforce the shared capacity cap (a
                    // transaction is one step; the implicit path caps the
                    // rest).
                    self.policy.cap(&mut self.undo_stack);
                }
            }
        }
        // Innermost commit at depth>0: no-op.
    }

    /// Undo the most recent transaction.
    ///
    /// Returns
    /// `Some(caret_before)` when a transaction was popped — the widget
    /// body MUST install this on its `Caret` signal via
    /// `caret.set_position(caret_before)`. Returns `None` if the undo
    /// stack was empty (no transactions to undo).
    fn undo(&mut self) -> Option<CaretPos> {
        self.abort_composition();
        let txn = self.undo_stack.pop()?;
        // D4 / A4-08: an undo ends any live typing run.
        self.policy.note_restore();
        // Capture the caret pair before consuming the transaction. The
        // popped transaction's `caret_before` is the position the
        // widget restores to AFTER the model edits are reverted; the
        // `caret_after` becomes the redo-stack transaction's
        // `caret_after` (so a subsequent `redo` returns the original
        // post-edit caret).
        let restored_caret_before = txn.caret_before;
        let stashed_caret_after = txn.caret_after;
        // Replay edits in REVERSE order, each one inverting the original
        // forward edit. The forward edit replaced `original_range` with
        // `new_text`; to undo, replace the post-edit range
        // `range.start..range.start + new_text.len()` (which is exactly
        // the recorded `range`) with `old_text`.
        let mut reverse_edits = Vec::with_capacity(txn.edits.len());
        for edit in txn.edits.iter().rev() {
            // Phase 3.1 D2: internal Edit storage is `Range<usize>`;
            // wrap as `Range<BytePos>` for the flipped trait surface.
            let undo_range = BytePos(edit.range.start)..BytePos(edit.range.end);
            // Apply the undo without going through `EditHistory::replace`
            // (that would re-record an edit). Direct dispatch to the
            // inner.
            //
            // A well-formed transaction records its edits in application
            // order with byte ranges valid against the running post-edit
            // state, so this reverse replay ALWAYS lands on an in-bounds,
            // char-aligned range and the inner `replace` always returns
            // `Ok`. A silently-swallowed `Err` here means a mis-recorded
            // transaction corrupted the range invariant (the Card-D
            // composition-commit-bypass class): assert loudly in debug so
            // the corruption surfaces instead of producing a phantom no-op
            // undo step + a stale document.
            let undo_result = self.inner.replace(undo_range, edit.old_text.as_str());
            debug_assert!(
                undo_result.is_ok(),
                "EditHistory::undo replayed a mis-recorded edit range \
                 (transaction internal-consistency invariant violated)"
            );
            // Build the forward-edit record for redo. The redo range is
            // edit.range.start..edit.range.start + old_text.len()
            // (post-undo positioning); the redo replacement re-applies
            // new_text.
            reverse_edits.push(Edit {
                range: edit.range.start..(edit.range.start + edit.old_text.len()),
                new_text: edit.old_text.clone(),
                old_text: edit.new_text.clone(),
            });
        }
        // Push the inverted transaction onto the redo stack so a
        // subsequent `redo()` can re-apply. The redo entry's caret pair
        // is the SWAPPED original pair: redo's `caret_before` is the
        // popped transaction's `caret_before` (caret state immediately
        // before redo replays the edit), and redo's `caret_after` is
        // the popped transaction's `caret_after` (the position the
        // widget should be at AFTER redo lands). This preserves the
        // invariant that `redo()` returns the original post-edit caret
        // for any transaction that was previously undone.
        self.redo_stack.push(Transaction {
            // Reverse so redo replays in the original forward order
            // when popped + iterated.
            edits: reverse_edits.into_iter().rev().collect(),
            caret_before: restored_caret_before,
            caret_after: stashed_caret_after,
        });
        Some(restored_caret_before)
    }

    /// Redo the most recently undone transaction.
    ///
    /// Returns
    /// `Some(caret_after)` when a transaction was popped from the redo
    /// stack — the widget body MUST install this on its `Caret` signal
    /// via `caret.set_position(caret_after)`. Returns `None` if the
    /// redo stack was empty.
    fn redo(&mut self) -> Option<CaretPos> {
        self.abort_composition();
        let txn = self.redo_stack.pop()?;
        // D4 / A4-08: a redo ends any live typing run.
        self.policy.note_restore();
        let restored_caret_after = txn.caret_after;
        let stashed_caret_before = txn.caret_before;
        let mut forward_edits = Vec::with_capacity(txn.edits.len());
        // The redo-stack transaction was stored FORWARD-ordered by `undo()`
        // (`reverse_edits.into_iter().rev().collect()`). Re-applying a
        // forward-ordered, position-DEPENDENT edit list requires FORWARD
        // iteration: each edit's recorded range is correct only when the
        // earlier edits have already been re-applied. Iterating `.rev()`
        // here replays the later edits at stale byte offsets, so when the
        // replacements change length the buffer is corrupted. Iterate
        // forward to faithfully reproduce the post-edit state.
        for edit in txn.edits.iter() {
            // The redo stack stored INVERTED edits: each "edit" describes
            // how to reverse the previous redo state back to the post-
            // redo state. Apply old_text → new_text (the forward
            // direction stored at undo time).
            //
            // Phase 3.1 D2: wrap internal Edit `Range<usize>` as
            // `Range<BytePos>` for the trait surface.
            let redo_range = BytePos(edit.range.start)..BytePos(edit.range.end);
            // Same internal-consistency invariant as `undo`: a well-formed
            // redo transaction replays forward onto in-bounds, char-aligned
            // ranges, so the inner `replace` always returns `Ok`. Assert
            // loudly in debug rather than swallow a corruption-induced `Err`.
            let redo_result = self.inner.replace(redo_range, edit.old_text.as_str());
            debug_assert!(
                redo_result.is_ok(),
                "EditHistory::redo replayed a mis-recorded edit range \
                 (transaction internal-consistency invariant violated)"
            );
            forward_edits.push(Edit {
                range: edit.range.start..(edit.range.start + edit.old_text.len()),
                new_text: edit.old_text.clone(),
                old_text: edit.new_text.clone(),
            });
        }
        // Push the re-applied transaction back onto the undo stack so a
        // subsequent `undo()` returns the original `caret_before` of
        // the now-redone transaction.
        self.undo_stack.push(Transaction {
            // `forward_edits` is already built in forward order (we now
            // iterate the redo-stack txn forward), matching the canonical
            // forward-ordered undo-stack `Transaction` shape — so push it
            // as-is to keep the undo↔redo round-trip symmetric. (Reversing
            // here would re-introduce the position-dependent corruption on
            // the next `undo()`.)
            edits: forward_edits,
            caret_before: stashed_caret_before,
            caret_after: restored_caret_after,
        });
        Some(restored_caret_after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> EditHistory<crate::GapBuffer> {
        EditHistory::new(crate::GapBuffer::from("hello"))
    }

    #[test]
    fn replace_records_single_edit_for_implicit_transaction() {
        let mut h = fresh();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        assert_eq!(h.inner(), "Hello");
        assert_eq!(h.undo_depth(), 1);
        assert_eq!(h.redo_depth(), 0);
    }

    #[test]
    fn undo_reverts_single_replace() {
        let mut h = fresh();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        // Phase 3.1 D4: caret-unaware path; undo returns Some(CaretPos(0))
        // sentinel.
        assert!(h.undo().is_some());
        assert_eq!(h.inner(), "hello");
        assert_eq!(h.undo_depth(), 0);
        assert_eq!(h.redo_depth(), 1);
    }

    #[test]
    fn redo_reapplies_undone_replace() {
        let mut h = fresh();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        assert!(h.undo().is_some());
        assert!(h.redo().is_some());
        assert_eq!(h.inner(), "Hello");
        assert_eq!(h.undo_depth(), 1);
        assert_eq!(h.redo_depth(), 0);
    }

    #[test]
    fn ime_replacement_commit_undo_restores_the_precomposition_selection() {
        for caret_aware in [false, true] {
            for (preedit, committed) in [("ni", "你"), ("素材", "素材")] {
                let mut history = EditHistory::new(crate::GapBuffer::from("left old right"));
                history.set_composition(5..8, preedit);
                let marked = history.composition_range().unwrap();
                let range = BytePos(marked.start)..BytePos(marked.end);
                if caret_aware {
                    history
                        .replace_with_caret(range, committed, CaretPos(5))
                        .unwrap();
                } else {
                    history.replace(range, committed).unwrap();
                }
                history.commit_composition();
                assert_eq!(history.full_text(), format!("left {committed} right"));
                assert_eq!(history.undo_depth(), 1, "one IME session is one edit");
                let caret = history.undo();
                assert!(caret.is_some());
                if caret_aware {
                    assert_eq!(caret, Some(CaretPos(5)));
                }
                assert_eq!(history.full_text(), "left old right");
                let caret = history.redo();
                assert!(caret.is_some());
                if caret_aware {
                    assert_eq!(caret, Some(CaretPos(5 + committed.chars().count())));
                }
                assert_eq!(history.full_text(), format!("left {committed} right"));
            }
        }
    }

    #[test]
    fn undo_returns_none_when_stack_empty() {
        let mut h = fresh();
        assert!(h.undo().is_none());
    }

    #[test]
    fn redo_returns_none_when_stack_empty() {
        let mut h = fresh();
        assert!(h.redo().is_none());
    }

    #[test]
    fn new_edit_clears_redo_stack() {
        let mut h = fresh();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        assert!(h.undo().is_some());
        assert_eq!(h.redo_depth(), 1);
        h.replace(BytePos(0)..BytePos(1), "X").unwrap();
        // Standard undo semantics: a new edit clears the redo stack.
        assert_eq!(h.redo_depth(), 0);
    }

    #[test]
    fn transaction_collapses_two_edits_into_one_undo_step() {
        let mut h = fresh();
        h.begin_transaction();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        h.replace(BytePos(1)..BytePos(2), "E").unwrap();
        h.commit_transaction();
        assert_eq!(h.inner(), "HEllo");
        assert_eq!(h.undo_depth(), 1);
        // ONE undo restores both replacements at once.
        assert!(h.undo().is_some());
        assert_eq!(h.inner(), "hello");
    }

    #[test]
    fn nested_transactions_collapse_with_innermost_commit_being_noop() {
        // Pitfall #3: innermost commit is a no-op until the outermost
        // commit fires. begin; begin; replace; commit; commit; → ONE
        // undo step.
        let mut h = fresh();
        h.begin_transaction();
        h.begin_transaction();
        h.replace(BytePos(0)..BytePos(1), "H").unwrap();
        h.commit_transaction(); // innermost — no-op
        assert_eq!(h.undo_depth(), 0); // not yet promoted
        h.commit_transaction(); // outermost — promotes
        assert_eq!(h.undo_depth(), 1);
        assert!(h.undo().is_some());
        assert_eq!(h.inner(), "hello");
    }

    #[test]
    fn empty_transaction_does_not_push_onto_undo_stack() {
        let mut h = fresh();
        h.begin_transaction();
        h.commit_transaction();
        assert_eq!(h.undo_depth(), 0);
    }

    #[test]
    fn extra_commit_without_begin_is_noop() {
        let mut h = fresh();
        h.commit_transaction();
        assert_eq!(h.undo_depth(), 0);
    }

    #[test]
    fn ime_commit_records_undoable_edit() {
        // Pitfall #7: commit_composition pushes a single-edit
        // transaction; set_composition does not. "hello" + insert "ni"
        // at byte 2 = "henillo" (7 chars).
        let mut h = fresh();
        h.set_composition(2..2, "ni");
        assert_eq!(h.inner(), "henillo");
        // No undo step yet — composition is in-flight.
        assert_eq!(h.undo_depth(), 0);
        h.commit_composition();
        assert_eq!(h.undo_depth(), 1);
        // Undoing the commit reverts to the pre-composition text.
        assert!(h.undo().is_some());
        assert_eq!(h.inner(), "hello");
    }

    #[test]
    fn ime_commit_without_active_composition_is_noop() {
        let mut h = fresh();
        h.commit_composition();
        assert_eq!(h.undo_depth(), 0);
    }

    // ── Card CN-cancel-restores-precomp-no-undo — abort_composition ──────
    //
    // Cancelling an IME composition (Escape / focus-loss / empty preedit)
    // must restore the pre-composition buffer — INCLUDING a selection that
    // composition-start replaced — and record NO undoable edit.

    /// **#15 (DATA LOSS).** Composition-start over a SELECTION replaces the
    /// selected text with the preedit (`set_composition(0..5, "か")` over
    /// "hello" → "か"). Aborting must restore the pre-composition "hello",
    /// NOT leave the buffer empty (the naive `replace(composition_range, "")`
    /// deletes the preedit while the original selection is already gone), and
    /// must record NO undoable edit.
    #[test]
    fn abort_composition_over_selection_restores_precomposition_text() {
        let mut h = fresh(); // "hello"
        h.set_composition(0..5, "か"); // selection-replace: "hello" → "か"
        assert_eq!(h.inner(), "か", "setup: preedit replaced the selection");
        assert_eq!(
            h.undo_depth(),
            0,
            "setup: in-flight composition is not undoable"
        );

        h.abort_composition();

        assert_eq!(
            h.inner(),
            "hello",
            "#15: abort must restore the pre-composition text the preedit \
             replaced, not leave the buffer empty"
        );
        assert_eq!(
            h.undo_depth(),
            0,
            "#9: aborting a composition is not a user edit — it must record \
             NOTHING on the undo stack"
        );
        assert_eq!(h.composition_range(), None, "abort clears the marker");
    }

    /// **#9 (SPURIOUS UNDO).** Aborting an append-composition records nothing
    /// undoable, so a subsequent `undo()` is a no-op and does NOT resurrect
    /// the discarded preedit as committed text.
    #[test]
    fn abort_composition_records_no_undoable_edit_no_resurrection() {
        let mut h = fresh(); // "hello"
        h.set_composition(5..5, "こんにちは"); // append preedit
        assert_eq!(h.inner(), "helloこんにちは");
        assert_eq!(h.undo_depth(), 0);

        h.abort_composition();

        assert_eq!(
            h.inner(),
            "hello",
            "abort reverts to the pre-composition text"
        );
        assert_eq!(h.undo_depth(), 0, "#9: no undoable edit recorded");
        // The undo stack is empty, so undo is inert — the discarded preedit
        // must NOT come back.
        assert!(h.undo().is_none(), "#9: nothing to undo after an abort");
        assert_eq!(
            h.inner(),
            "hello",
            "#9: undo after an abort must NOT resurrect the discarded preedit"
        );
    }

    /// **EDGE — abort with no active composition is an inert no-op** (never
    /// panics, records nothing, leaves content untouched).
    #[test]
    fn abort_composition_without_active_is_noop() {
        let mut h = fresh(); // "hello"
        h.abort_composition();
        assert_eq!(h.inner(), "hello");
        assert_eq!(h.undo_depth(), 0);
        assert_eq!(h.composition_range(), None);
    }

    /// **EDGE — adversarial preedits (astral emoji / ZWJ family / combining
    /// mark / CJK) over a full select-all all restore "hello" and record
    /// nothing.** These multibyte replacements are the historical
    /// byte-vs-USV bug triggers on the restore path.
    #[test]
    fn abort_composition_restores_across_adversarial_preedits() {
        for preedit in ["😀", "👨‍👩‍👧‍👦", "é", "が", "\u{0301}", ""] {
            let mut h = fresh(); // "hello"
            h.set_composition(0..5, preedit); // replace the whole selection
            h.abort_composition();
            assert_eq!(
                h.inner(),
                "hello",
                "abort must restore 'hello' after a {preedit:?} selection-replace"
            );
            assert_eq!(
                h.undo_depth(),
                0,
                "abort must record nothing for a {preedit:?} selection-replace"
            );
            assert_eq!(h.composition_range(), None);
        }
    }

    /// **CONTROL — a COMMITTED composition stays undoable.** The abort
    /// primitive must not disturb the commit path: `set_composition` +
    /// `commit_composition` still records exactly one undoable transaction
    /// that reverts to the pre-composition text.
    #[test]
    fn commit_composition_stays_undoable_after_abort_primitive_added() {
        let mut h = fresh(); // "hello"
        h.set_composition(5..5, "ni");
        h.commit_composition();
        assert_eq!(h.inner(), "helloni");
        assert_eq!(
            h.undo_depth(),
            1,
            "control: a committed composition IS undoable"
        );
        assert!(h.undo().is_some());
        assert_eq!(
            h.inner(),
            "hello",
            "control: undo reverts the committed composition"
        );
    }

    #[test]
    fn delegation_methods_pass_through_to_inner() {
        let h = EditHistory::new(crate::GapBuffer::from("hello"));
        assert_eq!(h.len(), BytePos(5));
        assert!(!h.is_empty());
        assert_eq!(h.text_slice(BytePos(0)..BytePos(3)).as_ref(), "hel");
        assert_eq!(h.composition_range(), None);
        assert_eq!(h.next_boundary(BytePos(0)), BytePos(1));
        assert_eq!(h.prev_boundary(BytePos(5)), BytePos(4));
    }

    #[test]
    fn replace_invalid_range_does_not_record_edit() {
        let mut h = fresh();
        let r = h.replace(BytePos(0)..BytePos(100), "X");
        assert!(r.is_err());
        assert_eq!(h.undo_depth(), 0);
        assert_eq!(h.inner(), "hello");
    }

    #[test]
    fn into_inner_returns_underlying_model() {
        let h = EditHistory::new(crate::GapBuffer::from("ABC"));
        let inner: crate::GapBuffer = h.into_inner();
        assert_eq!(inner, "ABC");
    }

    #[test]
    fn inner_mut_allows_direct_mutation_bypassing_history() {
        let mut h = fresh();
        let end = h.inner().len();
        h.inner_mut().replace(end..end, "!").expect("append");
        assert_eq!(h.inner(), "hello!");
        // No edit recorded because we bypassed the trait method.
        assert_eq!(h.undo_depth(), 0);
    }
}
