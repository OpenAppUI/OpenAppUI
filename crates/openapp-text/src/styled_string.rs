//! [`StyledString`] — the framework-default styled model.
//!
//! It implements the styled-text contract (`StyledTextModel: TextModel`).
//!
//! A run-list-over-[`String`] document that realizes the styled
//! surface with the framework-default [`RichStyle`] out of the box, so
//! `RichTextField`/`RichTextArea`, the HTML-paste normalizer,
//! and the bold/italic/underline/color keyboard shortcuts have a
//! concrete target without every app first authoring its own model.
//!
//! # Storage
//!
//! The document text is a single contiguous [`String`] (with OWNED
//! composition / version state and the [`crate::grapheme`] boundary
//! helpers) **plus** a parallel, sorted,
//! gap-free, non-overlapping list of `StyleRun`s that partitions the
//! entire `[0, text.len())` byte range. Each run stores a `len`-delta (run
//! length, not an absolute range), so an edit at byte `p` shifts only the
//! run containing `p`.
//!
//! # The three run-list invariants (re-established after every mutation)
//!
//! 1. **Coalesced** — no two ADJACENT runs are `PartialEq`-equal (equal
//!    neighbors would have merged).
//! 2. **No zero-length runs** — a `set_style` that fully overwrites a run,
//!    or a delete that empties one, leaves no `len == 0` entry (the
//!    silent-empty-run-accumulation leak CRATES test #13 guards).
//! 3. **Grapheme-aligned presentation** — the derived editing/painting view never splits a grapheme
//!    cluster (e.g. an emoji ZWJ sequence). Boundaries are snapped to
//!    grapheme boundaries via [`crate::grapheme`] — the SAME engine the
//!    plain [`TextModel::replace`] path uses; no
//!    second segmentation engine.
//!
//! Every public mutation funnels through one
//! re-partition → re-merge → grapheme-snap step
//! (`StyledString::normalize_runs`); raw imported runs stay scalar-aligned while all three view invariants hold after
//! each call and are checkable by `StyledString::debug_assert_invariants`.
//!
//! # Styled undo (D2b / CRATES #17)
//!
//! Style-aware undo restores text **and** style byte-identical. A plain
//! [`EditHistory<StyledString>`](crate::edit_history::EditHistory) reverts
//! only TEXT (it replays `replace`), which cannot restore a `set_style`-only
//! edit (no text change → nothing to replay). So [`StyledString`] owns a
//! snapshot undo stack of full `(text, runs)` states and implements
//! [`UndoableTextModel`] directly: every
//! styled mutation snapshots the pre-edit `(text, runs)` so `undo()`
//! restores both. Full snapshots are the only shape that restores style
//! byte-identically, including the `set_style`-only case.

use crate::caret::{BytePos, CaretPos};
use crate::error::TextError;
use crate::grapheme::{next_boundary, prev_boundary};
use crate::model::{TextModel, UndoableTextModel};
use crate::rich_style::RichStyle;
use crate::styled_model::{BoundaryInsertionStyle, StyledTextModel};
use crate::undo_policy::{StepDecision, UndoRunPolicy};
use core::fmt;
use core::ops::Range;
use std::any::Any;
use std::borrow::Cow;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Stable identity of one inline object — unique across every
/// [`StyledString`] in the process, for the life of the process.
///
/// Minted by [`StyledString::insert_object`], retired when its `U+FFFC` char
/// is deleted (any path), and **never reused** — a value that vanishes on a
/// delete cannot recur on a later insert, so a layout cache or selection keyed
/// on an `ObjectId` can trust it names at most one object ever. Uniqueness is
/// process-GLOBAL, not per-string: a document-tier cache (one per surface,
/// spanning every paragraph — [`crate::DocLayoutIndex`]) keys on the bare id,
/// and a paragraph merge carries both tables into one string, so two sibling
/// paragraphs minting the same id would collide in both. (Undo/redo restore an
/// id by value, not by re-minting: the mint counter is monotonic and is
/// deliberately NOT part of the undo snapshot — see
/// [`StyledString::insert_object`].)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(u64);

impl ObjectId {
    /// Wraps a raw object id. The styled string issues real ids; this rebuilds one from
    /// its raw value (a stored key, say), or names an id it never issued.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw value ([`Self::new`]'s inverse).
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// The process-global [`ObjectId`] mint (see the [`ObjectId`] uniqueness
/// contract). Relaxed is sufficient: the counter carries no other state.
static NEXT_OBJECT_ID: AtomicU64 = AtomicU64::new(0);
fn mint_object_id() -> ObjectId {
    ObjectId(NEXT_OBJECT_ID.fetch_add(1, Ordering::Relaxed))
}

/// The Unicode OBJECT REPLACEMENT CHARACTER (`U+FFFC`) — the single 3-byte
/// scalar that stands in a paragraph's text for one inline object. Because the
/// object IS this character, caret / selection / split / merge / undo offsets
/// inherit correctness from the ordinary text machinery; the object table only
/// has to ride the same mutations (see [`StyledString`] object methods).
pub const OBJECT_REPLACEMENT: char = '\u{FFFC}';

/// One inline-object table entry: a stable id, the byte offset of its `U+FFFC`
/// char, and the shared (`Rc`) app payload. The table is kept sorted by `pos`.
/// Manual `Debug` (an `Rc<dyn Any>` payload is not `Debug`) mirrors
/// [`crate::DocEmbed`].
#[derive(Clone)]
struct ObjectEntry {
    id: ObjectId,
    /// Byte offset of this object's `U+FFFC` char in the document text.
    pos: usize,
    /// Measure-cache version. Starts at `0`; bumped by
    /// [`StyledString::touch_object`] when the app signals the (shared,
    /// interior-mutable) payload changed, so the engine re-measures the object.
    /// Rides the undo [`Snapshot`] with the rest of the entry (a `Clone`), so
    /// undo/redo restore the version with the text.
    version: u64,
    payload: Rc<dyn Any>,
}

impl fmt::Debug for ObjectEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectEntry")
            .field("id", &self.id)
            .field("pos", &self.pos)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// One contiguous run of identically-styled text.
///
/// Stored as a `len`-delta (run length in bytes), not an absolute range —
/// an edit shifts only the touched run. The model maintains the
/// whole-document invariant `Σ run.len == text.len()`.
#[derive(Clone, Debug, PartialEq)]
struct StyleRun {
    /// Length of this run in bytes.
    len: usize,
    /// Style applied to every byte of this run.
    style: RichStyle,
}

/// Snapshot of the full `(text, runs, objects)` state for style-aware undo.
#[derive(Clone, Debug)]
struct Snapshot {
    /// The text, runs and objects at snapshot time, shared between every
    /// clone of the string that holds this step. A document history step or
    /// a layout copy clones the whole string; sharing keeps such a copy from
    /// duplicating each step's text.
    state: Rc<SnapshotState>,
    /// Caret USV position immediately BEFORE the snapshotted edit applied
    /// (restored on `undo`).
    caret_before: CaretPos,
    /// Caret USV position immediately AFTER the snapshotted edit committed
    /// (restored on `redo`).
    caret_after: CaretPos,
}

/// The restorable content of one [`Snapshot`].
#[derive(Clone, Debug)]
struct SnapshotState {
    text: String,
    runs: Vec<StyleRun>,
    /// The inline-object table at snapshot time — restored byte-for-byte with
    /// the text (payloads by `Rc` identity) so undo/redo carry objects with
    /// their characters. (The id COUNTER is not snapshotted; it stays
    /// monotonic so a restored id is never re-minted.)
    objects: Vec<ObjectEntry>,
}

impl Snapshot {
    fn new(state: SnapshotState, caret_before: CaretPos, caret_after: CaretPos) -> Self {
        Snapshot {
            state: Rc::new(state),
            caret_before,
            caret_after,
        }
    }

    /// The content to restore: taken when this is the last holder, copied
    /// when another clone of the string still holds the step.
    fn into_state(self) -> SnapshotState {
        Rc::try_unwrap(self.state).unwrap_or_else(|shared| (*shared).clone())
    }
}

/// The framework-default run-list-over-[`String`] styled model (D2b).
///
/// Implements BOTH [`TextModel`] (so the caret, IME and find pipeline work on
/// it unchanged) AND [`StyledTextModel`] with
/// `type Style = `[`RichStyle`] (the styled-run surface). See the
/// [module docs](self) for the storage strategy + invariants.
#[derive(Clone, Debug)]
pub struct StyledString {
    text: String,
    /// Sorted, contiguous, non-overlapping runs covering EXACTLY
    /// `[0, text.len())`. INVARIANT: `Σ runs[i].len == text.len()`; no two
    /// ADJACENT runs are `PartialEq`-equal; no run is zero-length;
    /// boundaries are scalar-aligned. This is the sole authored run source.
    runs: Vec<StyleRun>,
    /// Derived grapheme-aligned editing/painting view; never a source owner or
    /// snapshot input. Rebuilt from runs after each accepted source mutation.
    grapheme_runs: Vec<StyleRun>,
    /// The style returned for positions with no covering run (empty doc, or
    /// `style_at(len())`) and the default for newly-inserted plain text.
    default_style: RichStyle,
    /// Monotonic version counter (bumped on every mutation).
    version: u64,
    /// Active IME composition (preedit) range, owned by the model (unlike
    /// the `String` impl's thread-local sidecar).
    composition: Option<Range<usize>>,
    /// Pre-composition snapshot, captured the first time a composition
    /// becomes active (in `set_composition`) and consumed by
    /// `commit_composition` to push ONE undoable unit covering the whole
    /// composition session. Mirrors the `EditHistory<M>` contract
    /// (edit_history.rs:411-522): per-keystroke `set_composition` calls do
    /// NOT record undo entries — the single commit-time entry reverts the
    /// entire committed composition in one `undo()`. `None` when no
    /// composition session is in flight.
    pre_composition: Option<Snapshot>,
    /// Whether edits record undo steps. `false` for a string owned by a
    /// document paragraph: the document's own history is the only undo
    /// there, so a private stack would hold text nothing ever reads.
    records_history: bool,
    /// Snapshot undo stack (oldest at index 0). Each entry is the
    /// pre-edit `(text, runs)` state of one styled mutation.
    undo_stack: Vec<Snapshot>,
    /// Snapshot redo stack; cleared on any new styled edit.
    redo_stack: Vec<Snapshot>,
    /// Inline-object table: one entry per `U+FFFC` char in `text`, sorted by
    /// byte `pos`. INVARIANT: `pos` names a valid `U+FFFC` char boundary in
    /// `text`; ids are unique and never reused. Rides every text mutation via
    /// [`Self::splice_objects`] (delete-inside-range retires; after-edit
    /// shifts by the length delta) and every structural op
    /// ([`Self::adopt_object`], split/merge in [`crate::RichDocModel`]).
    objects: Vec<ObjectEntry>,
    /// Open-transaction nesting depth (`UndoableTextModel::begin/commit`).
    /// `0` ⇒ no transaction is open and each styled mutation is its own
    /// undo step (the baseline contract). `> 0` ⇒ a transaction is in
    /// flight: the per-mutation snapshots are still recorded individually,
    /// then COALESCED into one undo step by the OUTERMOST
    /// `commit_transaction`. Nested begins bump the depth; the innermost
    /// commit is a no-op until the outermost fires (the documented
    /// `UndoableTextModel` contract — collapse begin/commit edits into one
    /// undo step, nesting-aware).
    txn_depth: usize,
    /// The `undo_stack` length captured at the FIRST `begin_transaction`
    /// (depth `0 → 1`). The outermost `commit_transaction` truncates the
    /// stack back to `txn_floor + 1`, keeping ONLY the first snapshot
    /// recorded inside the transaction (the pre-transaction `(text, runs)`
    /// state) and dropping the intermediate ones — collapsing the whole
    /// transaction into a single undoable step. `None` outside a
    /// transaction.
    txn_floor: Option<usize>,
    /// The shared coalescing + capacity policy. Always caps the
    /// snapshot stack at [`crate::undo_policy::DEFAULT_MAX_UNDO_STEPS`],
    /// which is what defuses the historical unbounded-full-snapshot memory
    /// bomb (~100 KB rich text × 10 k keystrokes ≈ 1 GB). Typing-run
    /// coalescing is gated behind [`Self::set_coalesce_typing`] (default
    /// OFF) for programmatic edits. Widgets temporarily enable it through
    /// `TextModel::set_typing_edit` during TextInput dispatch and close the
    /// run on caret moves through `TextModel::break_typing_run`.
    policy: UndoRunPolicy,
    /// Whether single-grapheme insertions coalesce into one typing-run undo
    /// step (opt-in — see [`Self::set_coalesce_typing`]).
    coalesce_typing: bool,
}

mod source;
pub use source::{StyledSource, StyledSourceError};

impl Default for StyledString {
    fn default() -> Self {
        Self::new()
    }
}

impl StyledString {
    /// Iterate original scalar-aligned stored run attributes, independent of
    /// the derived grapheme painting view. Text is never normalized or reordered.
    pub fn source_runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &RichStyle)> + '_> {
        let req_start = range.start.0.min(self.text.len());
        let req_end = range.end.0.min(self.text.len());
        let mut out: Vec<(Range<BytePos>, &RichStyle)> = Vec::new();
        let mut cursor = 0usize;
        for run in &self.runs {
            let run_start = cursor;
            let run_end = cursor + run.len;
            cursor = run_end;
            if run_end <= req_start {
                continue;
            }
            if run_start >= req_end {
                break;
            }
            let clipped_start = run_start.max(req_start);
            let clipped_end = run_end.min(req_end);
            if clipped_end > clipped_start {
                out.push((BytePos(clipped_start)..BytePos(clipped_end), &run.style));
            }
        }
        Box::new(out.into_iter())
    }

    /// Capture immutable text, raw run/default intent and original object IDs.
    /// Input composition and history are intentionally not part of this value.
    pub fn capture_source(&self) -> StyledSource {
        StyledSource {
            text: self.text.clone(),
            runs: self.runs.clone(),
            default_style: self.default_style.clone(),
            objects: self.objects.clone(),
        }
    }
    /// Own a validated retained source without creating an input/history session.
    /// A captured source retains its original object IDs; authored copies use
    /// the existing copied_source mint instead of this snapshot restoration.
    pub fn from_source(source: StyledSource) -> Self {
        let mut value = Self {
            text: source.text,
            runs: source.runs,
            default_style: source.default_style,
            objects: source.objects,
            ..Self::new()
        };
        value.normalize_runs();
        value
    }
    /// Build a string from `text` and the byte length and style of its consecutive
    /// pieces, which must cover it. The result equals appending the pieces one by
    /// one, without a history of doing so.
    pub(crate) fn from_pieces(text: String, pieces: Vec<(usize, RichStyle)>) -> Self {
        let mut value = Self {
            runs: pieces
                .into_iter()
                .map(|(len, style)| StyleRun { len, style })
                .collect(),
            text,
            ..Self::new()
        };
        snap_style_runs(&value.text, &mut value.runs, None);
        value.normalize_runs();
        value
    }
    pub(crate) fn restyle_source(&mut self, range: Range<BytePos>, style: RichStyle) {
        if range.start >= range.end
            || range.end.0 > self.text.len()
            || !self.text.is_char_boundary(range.start.0)
            || !self.text.is_char_boundary(range.end.0)
        {
            return;
        }
        let before = self.runs.clone();
        self.restyle_range(range.start.0, range.end.0, style);
        if before != self.runs {
            self.version = self.version.wrapping_add(1);
        }
    }
    pub(crate) fn source_fragment(&self, range: Range<BytePos>) -> Self {
        let raw = self
            .source_runs_in(range.clone())
            .map(|(span, style)| StyleRun {
                len: span.end.0 - span.start.0,
                style: style.clone(),
            })
            .collect();
        Self::from_source(StyledSource {
            text: self.text[range.start.0..range.end.0].to_owned(),
            runs: raw,
            default_style: self
                .boundary_insertion_style(range.start, BoundaryInsertionStyle::Active),
            objects: self
                .objects
                .iter()
                .filter(|object| object.pos >= range.start.0 && object.pos < range.end.0)
                .map(|object| ObjectEntry {
                    pos: object.pos - range.start.0,
                    ..object.clone()
                })
                .collect(),
        })
    }
    pub(crate) fn append_source(&mut self, source: &Self) {
        let base = self.text.len();
        self.text.push_str(&source.text);
        self.runs.extend(source.runs.iter().cloned());
        for object in &source.objects {
            self.adopt_object(
                object.id,
                BytePos(object.pos + base),
                Rc::clone(&object.payload),
            );
        }
        self.normalize_runs();
        self.version = self.version.wrapping_add(1);
    }
    // Native source transfer/case operations may preserve scalar style cuts.
    // Interactive replacement keeps its separate changed-cluster snapping.
    pub(crate) fn insert_source_styled(
        &mut self,
        at: BytePos,
        text: &str,
        style: RichStyle,
    ) -> BytePos {
        self.replace_source_styled(at..at, text, style)
    }
    // Native retained-source operations use the SAME splice engine without
    // rewriting attributes of unselected scalars in a newly joined cluster.
    pub(crate) fn replace_source_styled(
        &mut self,
        range: Range<BytePos>,
        text: &str,
        style: RichStyle,
    ) -> BytePos {
        let (start, end) = (range.start.0, range.end.0);
        assert!(
            start <= end
                && end <= self.text.len()
                && self.text.is_char_boundary(start)
                && self.text.is_char_boundary(end)
        );
        if start == end && text.is_empty() {
            return range.end;
        }
        self.text.replace_range(start..end, text);
        self.trim_spare_text();
        self.splice_runs_in(start, end, text.len(), style, false);
        self.splice_objects(start, end, text.len());
        self.version = self.version.wrapping_add(1);
        BytePos(start + text.len())
    }

    /// Fork current retained source through the existing object-ID mint.
    /// Snapshot Clone deliberately preserves identities/history for Undo;
    /// authored copies instead own fresh objects and no input/history session.
    /// Run/default styles and opaque payload Rcs remain exactly shared values.
    pub(crate) fn copied_source(&self) -> Self {
        let mut copy = Self {
            text: self.text.clone(),
            runs: self.runs.clone(),
            default_style: self.default_style.clone(),
            objects: self
                .objects
                .iter()
                .map(|object| ObjectEntry {
                    id: mint_object_id(),
                    pos: object.pos,
                    version: 0,
                    payload: Rc::clone(&object.payload),
                })
                .collect(),
            ..Self::new()
        };
        copy.refresh_grapheme_runs();
        copy.debug_assert_invariants();
        copy
    }
    pub(crate) fn current_styles(&self) -> impl Iterator<Item = &RichStyle> {
        self.runs
            .iter()
            .map(|run| &run.style)
            .chain(std::iter::once(&self.default_style))
    }
    pub(crate) fn map_current_styles(&mut self, map: &impl Fn(&RichStyle) -> RichStyle) -> bool {
        use openapp_geo::MemoEq as _;
        let mut changed = false;
        for old in self
            .runs
            .iter_mut()
            .map(|r| &mut r.style)
            .chain(std::iter::once(&mut self.default_style))
        {
            let new = map(old);
            if !old.memo_eq(&new) {
                *old = new;
                changed = true;
            }
        }
        if changed {
            self.normalize_runs();
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    // Validated scalar-origin output from the canonical case emitter. Publish
    // one paragraph rewrite/snapshot, rather than one StyledString history
    // snapshot per changed scalar. Source/object/default owners stay here.
    pub(crate) fn apply_case_splices(&mut self, plans: &[(Range<BytePos>, String, RichStyle)]) {
        if plans.is_empty() {
            return;
        }
        let first = plans[0].0.start;
        let caret_before = self.byte_to_caret_pos(first);
        let decision = self.begin_edit(false, caret_before);
        let before = match decision {
            StepDecision::NewStep => Some(self.snapshot(caret_before, caret_before)),
            StepDecision::Coalesce => None,
        };
        let runs: Vec<_> = self
            .source_runs_in(BytePos(0)..self.len())
            .map(|(range, style)| (range, style.clone()))
            .collect();
        let mut text = String::with_capacity(self.text.len());
        let mut styles = Vec::new();
        let mut run = 0;
        fn original(
            source: &str,
            runs: &[(Range<BytePos>, RichStyle)],
            run: &mut usize,
            lo: usize,
            hi: usize,
            text: &mut String,
            styles: &mut Vec<StyleRun>,
        ) {
            if lo >= hi {
                return;
            }
            text.push_str(&source[lo..hi]);
            while *run < runs.len() && runs[*run].0.end.0 <= lo {
                *run += 1;
            }
            let mut at = lo;
            while at < hi {
                let (range, style) = &runs[*run];
                let end = range.end.0.min(hi);
                styles.push(StyleRun {
                    len: end - at,
                    style: style.clone(),
                });
                at = end;
                if at == range.end.0 {
                    *run += 1;
                }
            }
        }
        let mut cursor = 0;
        for (range, out, style) in plans {
            debug_assert!(
                range.start.0 >= cursor && self.text.get(range.start.0..range.end.0).is_some()
            );
            debug_assert!(!self
                .objects
                .iter()
                .any(|o| o.pos >= range.start.0 && o.pos < range.end.0));
            original(
                &self.text,
                &runs,
                &mut run,
                cursor,
                range.start.0,
                &mut text,
                &mut styles,
            );
            text.push_str(out);
            if !out.is_empty() {
                styles.push(StyleRun {
                    len: out.len(),
                    style: style.clone(),
                });
            }
            cursor = range.end.0;
        }
        original(
            &self.text,
            &runs,
            &mut run,
            cursor,
            self.text.len(),
            &mut text,
            &mut styles,
        );
        // The object table is already sorted. All changed ranges exclude atoms;
        // advance the same validated splices once over the original positions.
        let mut next = 0;
        let mut removed = 0;
        let mut inserted = 0;
        for object in &mut self.objects {
            while next < plans.len() && plans[next].0.end.0 <= object.pos {
                removed += plans[next].0.end.0 - plans[next].0.start.0;
                inserted += plans[next].1.len();
                next += 1;
            }
            object.pos = object.pos - removed + inserted;
        }
        self.text = text;
        self.runs = styles;
        self.normalize_runs();
        self.clamp_composition();
        self.version = self.version.wrapping_add(1);
        let caret_after = self.byte_to_caret_pos(BytePos(self.text.len()));
        self.commit_step(decision, before, caret_after);
        self.debug_assert_invariants();
    }

    fn replace_with_recorded_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        recorded_caret: Option<CaretPos>,
    ) -> Result<BytePos, TextError> {
        let start = range.start.0;
        let end = range.end.0;
        if start > end || end > self.text.len() {
            return Err(TextError::InvalidByteRange);
        }
        if !self.text.is_char_boundary(start) || !self.text.is_char_boundary(end) {
            return Err(TextError::InvalidByteRange);
        }
        // No-op guard: a degenerate empty replacement (start == end and no
        // inserted text) changes neither text nor runs. Return Ok WITHOUT
        // snapshotting, recording undo, clearing the redo branch, or bumping
        // version — an inert edit must not burn an undo step or discard a
        // valid redo branch. (The range was already validated above, so
        // `start` is a valid char-boundary cursor to return.)
        if start == end && with.is_empty() {
            return Ok(BytePos(end));
        }
        let insert_style = self.typed_style(start..end);
        // An input method finishes by replacing the whole marked text and then
        // committing. That edit undoes to the text from before the composition,
        // not to the provisional text it overwrites.
        let session = if self.composition == Some(start..end) {
            self.pre_composition.take()
        } else {
            None
        };
        let caret_before = recorded_caret
            .map(|caret| CaretPos(caret.0.min(self.text.chars().count())))
            .unwrap_or_else(|| self.byte_to_caret_pos(BytePos(start)));
        // D4 / A4-08: consult the shared policy. A single-grapheme insertion
        // coalesces into the live typing run (no per-keystroke clone); a
        // structural edit opens a new capped step.
        let typing = session.is_none() && self.is_typing_insert(start, end, with);
        let decision = self.begin_edit(typing, self.byte_to_caret_pos(BytePos(start)));
        let pre_snap = match decision {
            StepDecision::NewStep => {
                Some(session.unwrap_or_else(|| self.snapshot(caret_before, caret_before)))
            }
            StepDecision::Coalesce => None,
        };
        self.text.replace_range(start..end, with);
        self.trim_spare_text();
        self.splice_runs(start, end, with.len(), insert_style);
        self.splice_objects(start, end, with.len());
        let new_end = start + with.len();
        let caret_after = self.byte_to_caret_pos(BytePos(new_end));
        self.commit_step(decision, pre_snap, caret_after);
        // Clamp composition to the new content bounds.
        self.clamp_composition();
        self.version = self.version.wrapping_add(1);
        Ok(BytePos(new_end))
    }

    /// An empty styled document (no text, no runs, default style `plain`).
    pub fn new() -> Self {
        Self {
            text: String::new(),
            runs: Vec::new(),
            grapheme_runs: Vec::new(),
            default_style: RichStyle::plain(),
            version: 0,
            composition: None,
            pre_composition: None,
            records_history: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            objects: Vec::new(),
            txn_depth: 0,
            txn_floor: None,
            policy: UndoRunPolicy::new(),
            coalesce_typing: false,
        }
    }

    /// A styled document seeded with `text`, all of it carrying `style`.
    pub fn with_text(text: impl Into<String>, style: RichStyle) -> Self {
        let text = text.into();
        let runs = if text.is_empty() {
            Vec::new()
        } else {
            vec![StyleRun {
                len: text.len(),
                style: style.clone(),
            }]
        };
        let mut model = Self {
            text,
            runs,
            grapheme_runs: Vec::new(),
            default_style: style,
            version: 0,
            composition: None,
            pre_composition: None,
            records_history: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            objects: Vec::new(),
            txn_depth: 0,
            txn_floor: None,
            policy: UndoRunPolicy::new(),
            coalesce_typing: false,
        };
        model.normalize_runs();
        model
    }

    /// Borrow the whole document text.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    // ─────────────────────────────────────────────────────────────────
    // Inline objects (Phase 8 / IE1)
    // ─────────────────────────────────────────────────────────────────

    /// Insert an inline object at byte `at`: mint a `U+FFFC`
    /// ([`OBJECT_REPLACEMENT`]) char AND a table entry (a fresh, never-reused
    /// [`ObjectId`] → `payload`); return the id.
    ///
    /// The char adopts the NEIGHBOR text style at the boundary (left-bias),
    /// exactly like a typed character — typing beside an object inherits
    /// the real text style, never a synthetic object style. Records ONE undo
    /// step (the char + the entry revert together). Deleting the char by ANY
    /// path (delete / backspace / replace / selection edit) retires the entry
    /// via `Self::splice_objects`; there is no separate "remove object" call.
    ///
    /// `at` is clamped to `[0, len]` and snapped down to a char boundary.
    pub fn insert_object(&mut self, at: BytePos, payload: Rc<dyn Any>) -> ObjectId {
        let at = floor_char_boundary(&self.text, at.0.min(self.text.len()));
        let id = mint_object_id();

        // Boundary (left-bias) style — the typed-character convention — so the
        // object char is styled like its left neighbor and text typed after it
        // inherits the same real text style.
        let style = self.boundary_insertion_style(BytePos(at), BoundaryInsertionStyle::Active);
        let caret_before = self.byte_to_caret_pos(BytePos(at));
        let snap = self.snapshot(caret_before, caret_before);

        let mut buf = [0u8; 4];
        let encoded = OBJECT_REPLACEMENT.encode_utf8(&mut buf);
        let obj_len = encoded.len();
        self.text.insert_str(at, encoded);
        self.splice_runs(at, at, obj_len, style);
        // Shift any existing entries at/after `at` right by `obj_len`, then add
        // the new one at `at`.
        self.splice_objects(at, at, obj_len);
        let idx = self.objects.partition_point(|e| e.pos < at);
        self.objects.insert(
            idx,
            ObjectEntry {
                id,
                pos: at,
                version: 0,
                payload,
            },
        );

        let mut snap = snap;
        snap.caret_after = self.byte_to_caret_pos(BytePos(at + obj_len));
        self.invalidate_composition_session_snapshot();
        self.record_undo(snap);
        self.clamp_composition();
        self.version = self.version.wrapping_add(1);
        id
    }

    /// The inline object whose `U+FFFC` char starts at byte `pos`, if any —
    /// its id and a clone of the shared payload `Rc`.
    pub fn object_at(&self, pos: BytePos) -> Option<(ObjectId, Rc<dyn Any>)> {
        self.objects
            .iter()
            .find(|e| e.pos == pos.0)
            .map(|e| (e.id, e.payload.clone()))
    }

    /// Enumerate every inline object in byte-position order: `(id, byte_pos,
    /// payload)`. The payload `Rc` is cloned (shared, not deep).
    pub fn objects(&self) -> impl Iterator<Item = (ObjectId, BytePos, Rc<dyn Any>)> + '_ {
        self.objects
            .iter()
            .map(|e| (e.id, BytePos(e.pos), e.payload.clone()))
    }

    /// The shared payload `Rc` of the inline object `id`, if it is live.
    /// Id-keyed counterpart of [`Self::object_at`] (which
    /// is byte-position keyed): the widget paint has the object's id from
    /// [`crate::BlockLayout::object_ids`] and resolves the payload to hand
    /// the app [`crate::DocObjectRenderer`] without re-deriving a byte pos.
    pub fn object_payload(&self, id: ObjectId) -> Option<Rc<dyn Any>> {
        self.objects
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.payload.clone())
    }

    /// Byte offsets of every inline-object `U+FFFC` char, sorted. Used by the
    /// [`crate::RichDocModel`] run-format ops to SKIP object bytes (objects
    /// carry no run flags). No `Rc` clones.
    pub(crate) fn object_positions(&self) -> Vec<usize> {
        self.objects.iter().map(|e| e.pos).collect()
    }

    /// Register an object entry at an EXISTING `U+FFFC` char at `pos`, WITHOUT
    /// mutating text (the char is already present — carried by a run-copy in a
    /// split/merge). Keeps the global mint monotonic past `id` so a later mint
    /// cannot collide (a no-op for in-process ids; it guards ids adopted from
    /// a future persistence path). Crate-internal: only
    /// [`crate::RichDocModel`] structural ops call it.
    pub(crate) fn adopt_object(&mut self, id: ObjectId, pos: BytePos, payload: Rc<dyn Any>) {
        let pos = pos.0;
        debug_assert!(
            self.text[pos..].starts_with(OBJECT_REPLACEMENT),
            "adopt_object: byte {pos} is not a U+FFFC char"
        );
        NEXT_OBJECT_ID.fetch_max(id.0 + 1, Ordering::Relaxed);
        let idx = self.objects.partition_point(|e| e.pos < pos);
        // A structural carry (split/merge) resets the version to 0: the object's
        // line context changed, so a re-measure on the next relayout (cache miss
        // vs the pre-carry version) is correct. The id is preserved, so no stale
        // cache slot survives.
        self.objects.insert(
            idx,
            ObjectEntry {
                id,
                pos,
                version: 0,
                payload,
            },
        );
    }

    // Original-source binding: register semantics at an existing raw placeholder.
    // This never edits text/runs/defaults or enters the interactive Undo stack.
    pub(crate) fn bind_stored_object(
        &mut self,
        pos: BytePos,
        payload: Rc<dyn Any>,
    ) -> Option<ObjectId> {
        if !self
            .text
            .get(pos.0..)
            .is_some_and(|text| text.starts_with(OBJECT_REPLACEMENT))
            || self.object_at(pos).is_some()
        {
            return None;
        }
        let id = mint_object_id();
        self.adopt_object(id, pos, payload);
        self.touch_object(id);
        Some(id)
    }

    /// Replace an owned native object's immutable semantics without changing its
    /// ObjectId, source byte or stored run styles. Native graph import only.
    pub(crate) fn replace_object_payload(&mut self, id: ObjectId, payload: Rc<dyn Any>) -> bool {
        let Some(entry) = self.objects.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        if Rc::ptr_eq(&entry.payload, &payload) {
            return false;
        }
        entry.payload = payload;
        self.touch_object(id)
    }

    /// The measure-cache version of the inline object `id`, if it is live.
    /// The engine keys the object measure cache on
    /// `(ObjectId, version)`; the widget reads this to build the layout input.
    pub fn object_version(&self, id: ObjectId) -> Option<u64> {
        self.objects.iter().find(|e| e.id == id).map(|e| e.version)
    }

    /// Signal that inline object `id`'s (shared, interior-mutable) payload
    /// changed: bump its measure-cache version so the engine re-measures it on
    /// the next relayout, and bump the string version so a version-keyed
    /// paragraph reshape runs. Returns `false` (and changes nothing) for an
    /// unknown id.
    ///
    /// This is the inline-object mirror of [`crate::RichDocModel::touch_embed`]:
    /// the model cannot observe an `Rc` payload mutation, so the app announces
    /// it. NOT an undo step (a payload version bump is a repaint signal, not a
    /// document edit — like `touch_embed`).
    pub fn touch_object(&mut self, id: ObjectId) -> bool {
        if let Some(e) = self.objects.iter_mut().find(|e| e.id == id) {
            e.version = e.version.wrapping_add(1);
            self.version = self.version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    // ─────────────────────────────────────────────────────────────────
    // Run-list helpers
    // ─────────────────────────────────────────────────────────────────

    /// Re-establish the three run-list invariants: snap
    /// boundaries to grapheme clusters, drop zero-length runs, coalesce
    /// adjacent `PartialEq`-equal runs, and finally pad/trim so
    /// `Σ len == text.len()`.
    ///
    /// Called at the end of every mutation. Idempotent.
    fn normalize_runs(&mut self) {
        let text_len = self.text.len();

        // (0) Reconcile total length: if the run list undershoots the text
        // (e.g. after a pure-insert that didn't extend a run), append a
        // default-styled run for the tail; if it overshoots, trim. This is
        // defensive — the mutators below keep Σ len == text.len() — but
        // guarantees the partition is gap-free even if a caller path
        // slipped.
        //
        // HARDENING NOTE (Phase 6 airtight pass): both the undershoot-`push`
        // and overshoot-`trim` arms are DEAD-DEFENSIVE. `splice_runs` and
        // `restyle_range` rebuild the partition from scratch against the
        // ALREADY-MUTATED `self.text`, so `sum == text_len` on entry on every
        // public path; verified by an instrumented probe across 4000+ proptest
        // cases + the full lib/behavior suites (0 entries ever had
        // `sum != text_len`). They are retained because they make the
        // invariant TOTAL (a future mutator that slips cannot corrupt the
        // partition) — not because any current caller reaches them.
        let sum: usize = self.runs.iter().map(|r| r.len).sum();
        if sum < text_len {
            self.runs.push(StyleRun {
                len: text_len - sum,
                style: self.default_style.clone(),
            });
        } else if sum > text_len {
            let mut excess = sum - text_len;
            while excess > 0 {
                match self.runs.last_mut() {
                    Some(last) if last.len > excess => {
                        last.len -= excess;
                        excess = 0;
                    }
                    Some(last) => {
                        excess -= last.len;
                        self.runs.pop();
                    }
                    None => break,
                }
            }
        }

        // Scalar-aligned source remains exact. Interactive replacement snaps only
        // its changed cluster band; the grapheme read projection is derived below.

        // (2) Drop zero-length runs.
        self.runs.retain(|r| r.len > 0);

        // (3) Coalesce adjacent equal-style runs.
        self.coalesce_adjacent();

        // Empty doc → no runs.
        if self.text.is_empty() {
            self.runs.clear();
        }

        self.refresh_grapheme_runs();
        self.debug_assert_invariants();
    }

    /// Snap every internal run boundary to a grapheme-cluster boundary. A
    /// boundary at byte `b` that falls mid-cluster is advanced to the next
    /// grapheme boundary, transferring the straddling bytes from the run
    /// AFTER the boundary into the run BEFORE it. The terminal boundary
    /// (`text.len()`) is always a cluster boundary, so it never moves.
    fn refresh_grapheme_runs(&mut self) {
        let mut projected = self.runs.clone();
        snap_style_runs(&self.text, &mut projected, None);
        projected.retain(|run| run.len != 0);
        let mut merged: Vec<StyleRun> = Vec::with_capacity(projected.len());
        for run in projected {
            if let Some(last) = merged.last_mut().filter(|last| last.style == run.style) {
                last.len += run.len;
            } else {
                merged.push(run);
            }
        }
        self.grapheme_runs = merged;
    }

    /// Fold adjacent runs whose styles are `PartialEq`-equal into one.
    fn coalesce_adjacent(&mut self) {
        if self.runs.len() < 2 {
            return;
        }
        let mut merged: Vec<StyleRun> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.style == run.style {
                    last.len += run.len;
                    continue;
                }
            }
            merged.push(run);
        }
        self.runs = merged;
    }

    /// Debug-only whole-document invariant check (compiled out in release).
    fn debug_assert_invariants(&self) {
        if cfg!(debug_assertions) {
            let sum: usize = self.runs.iter().map(|r| r.len).sum();
            debug_assert_eq!(
                sum,
                self.text.len(),
                "StyledString: Σ run lengths ({sum}) != text.len() ({})",
                self.text.len()
            );
            debug_assert!(
                self.runs.iter().all(|r| r.len > 0),
                "StyledString: a zero-length run survived normalization"
            );
            for w in self.runs.windows(2) {
                debug_assert!(
                    w[0].style != w[1].style,
                    "StyledString: adjacent equal-style runs survived coalescing"
                );
            }
            // Original source boundaries remain scalar-aligned.
            let mut acc = 0usize;
            for r in &self.runs[..self.runs.len().saturating_sub(1)] {
                acc += r.len;
                debug_assert!(
                    self.text.is_char_boundary(acc),
                    "StyledString: run boundary {acc} not on a char boundary"
                );
            }
        }
    }

    /// Splice the run list for a text-replacement of `[start, end)` whose
    /// inserted text has byte length `insert_len`, applying `style` to the
    /// inserted span. Maintains `Σ len == text.len()` against the
    /// ALREADY-MUTATED `self.text`.
    fn splice_runs(&mut self, start: usize, end: usize, insert_len: usize, style: RichStyle) {
        self.splice_runs_in(start, end, insert_len, style, true);
    }
    fn splice_runs_in(
        &mut self,
        start: usize,
        end: usize,
        insert_len: usize,
        style: RichStyle,
        snap: bool,
    ) {
        // Build a fresh partition: [before start] + [styled insert] + [after end].
        let mut new_runs: Vec<StyleRun> = Vec::with_capacity(self.runs.len() + 2);
        let mut cursor = 0usize; // walks the PRE-edit byte space
        for run in &self.runs {
            let run_start = cursor;
            let run_end = cursor + run.len;
            // Portion of this run strictly before `start`.
            if run_start < start {
                let keep_end = run_end.min(start);
                if keep_end > run_start {
                    new_runs.push(StyleRun {
                        len: keep_end - run_start,
                        style: run.style.clone(),
                    });
                }
            }
            // Portion of this run at/after `end` (post-deletion tail).
            if run_end > end {
                let tail_start = run_start.max(end);
                if run_end > tail_start {
                    new_runs.push(StyleRun {
                        len: run_end - tail_start,
                        style: run.style.clone(),
                    });
                }
            }
            cursor = run_end;
        }
        // Insert the styled span at the splice point. Find the insertion
        // index = number of bytes kept before `start`.
        if insert_len > 0 {
            let mut before_len = 0usize;
            let mut insert_idx = new_runs.len();
            for (i, r) in new_runs.iter().enumerate() {
                if before_len >= start {
                    insert_idx = i;
                    break;
                }
                before_len += r.len;
            }
            new_runs.insert(
                insert_idx,
                StyleRun {
                    len: insert_len,
                    style,
                },
            );
        }
        self.runs = new_runs;
        let band = grapheme_floor(&self.text, start)..grapheme_ceil(&self.text, start + insert_len);
        if snap {
            snap_style_runs(&self.text, &mut self.runs, Some(band));
        }
        self.normalize_runs();
    }

    /// Ride the inline-object table over a text replacement of `[start, end)`
    /// whose inserted text has byte length `insert_len`. An object whose
    /// `U+FFFC` char falls INSIDE the deleted range `[start, end)` is retired
    /// (its char is gone); an object AT or AFTER `end` shifts by the length
    /// delta; an object strictly BEFORE `start` is untouched.
    ///
    /// Called from every text-mutating path (`replace`, `replace_styled`,
    /// `set_composition`, `insert_object`) right after the text + run splice,
    /// against the ALREADY-MUTATED `self.text`. The object char is a single
    /// grapheme unit, so a boundary-stepped backspace/delete deletes it whole —
    /// the `[start, end)` retire arm fires on exactly one entry.
    fn splice_objects(&mut self, start: usize, end: usize, insert_len: usize) {
        let removed = end.saturating_sub(start);
        let delta = insert_len as isize - removed as isize;
        // Retire entries whose char is inside the deleted range.
        self.objects.retain(|e| !(e.pos >= start && e.pos < end));
        // Shift entries at/after the edit end by the length delta.
        if delta != 0 {
            for e in &mut self.objects {
                if e.pos >= end {
                    e.pos = (e.pos as isize + delta) as usize;
                }
            }
        }
        // Positions stay sorted (a monotonic shift preserves order; the retain
        // preserves relative order too).
        debug_assert!(
            self.objects.windows(2).all(|w| w[0].pos < w[1].pos),
            "object table must stay strictly pos-ordered"
        );
    }

    /// Apply `style` to the grapheme-snapped `[start, end)` byte range
    /// without changing text. Re-partitions the overlapped runs.
    fn restyle_range(&mut self, start: usize, end: usize, style: RichStyle) {
        if start >= end {
            return;
        }
        let mut new_runs: Vec<StyleRun> = Vec::with_capacity(self.runs.len() + 2);
        let mut cursor = 0usize;
        for run in &self.runs {
            let run_start = cursor;
            let run_end = cursor + run.len;
            // Left part (before the restyle range): keep original style.
            let left_end = run_end.min(start);
            if left_end > run_start {
                new_runs.push(StyleRun {
                    len: left_end - run_start,
                    style: run.style.clone(),
                });
            }
            // Overlap with the restyle range: take the new style.
            let ov_start = run_start.max(start);
            let ov_end = run_end.min(end);
            if ov_end > ov_start {
                new_runs.push(StyleRun {
                    len: ov_end - ov_start,
                    style: style.clone(),
                });
            }
            // Right part (after the restyle range): keep original style.
            let right_start = run_start.max(end);
            if run_end > right_start {
                new_runs.push(StyleRun {
                    len: run_end - right_start,
                    style: run.style.clone(),
                });
            }
            cursor = run_end;
        }
        self.runs = new_runs;
        self.normalize_runs();
    }

    /// Take a full snapshot of the current `(text, runs)` state for undo.
    fn snapshot(&self, caret_before: CaretPos, caret_after: CaretPos) -> Snapshot {
        Snapshot::new(
            SnapshotState {
                text: self.text.clone(),
                runs: self.runs.clone(),
                objects: self.objects.clone(),
            },
            caret_before,
            caret_after,
        )
    }

    /// Push a pre-edit snapshot onto the undo stack as a NEW (structural)
    /// step and clear redo (standard undo semantics: a new edit invalidates
    /// the redo branch). Ends any live typing run and enforces the shared
    /// capacity cap. Used by the structural paths (`set_style`,
    /// `insert_object`, composition commit) that always open their own step.
    fn record_undo(&mut self, snap: Snapshot) {
        if !self.records_history {
            return;
        }
        self.redo_stack.clear();
        // A structural edit always opens a new step and ends the typing run.
        let _ = self.policy.note_edit(false);
        if self.transaction_has_snapshot() {
            self.undo_stack
                .last_mut()
                .expect("transaction snapshot")
                .caret_after = snap.caret_after;
        } else {
            self.undo_stack.push(snap);
        }
        // D4 / A4-08: bound the snapshot stack (the memory-bomb fix).
        self.cap_undo_stack();
    }

    /// Enforce the shared capacity cap, but NEVER while an
    /// explicit transaction is open (`txn_depth > 0`). Dropping the oldest
    /// step mid-transaction would invalidate the `txn_floor` index the
    /// outermost `commit_transaction` truncates to (e.g. a Findable
    /// replace-all over > 100 matches). The transaction collapses to one
    /// step at commit, and the cap is re-enforced there and on the next
    /// non-transaction edit.
    fn cap_undo_stack(&mut self) {
        if self.txn_depth == 0 {
            self.policy.cap(&mut self.undo_stack);
        }
    }

    /// Classify a text edit for the shared coalescing policy: a
    /// single-grapheme pure insertion (no deletion) is the coalescible typing
    /// unit; everything else (delete, multi-grapheme paste, newline) is
    /// structural. Gated by [`Self::set_coalesce_typing`] so the default
    /// per-edit contract is preserved until a consumer opts in.
    fn is_typing_insert(&self, start: usize, end: usize, inserted: &str) -> bool {
        self.coalesce_typing
            && start == end
            && !inserted.is_empty()
            && !inserted.contains(crate::is_hard_break)
            && next_boundary(inserted, 0) == inserted.len()
    }

    /// Open a text edit: invalidate a stale composition session snapshot,
    /// clear the redo branch, and let the shared policy decide whether this
    /// edit opens a new undo step or coalesces into the live typing run.
    fn begin_edit(&mut self, typing: bool, insertion_caret: CaretPos) -> StepDecision {
        // Direct caret-signal writes do not emit navigation events. An edit
        // elsewhere in the document still starts its own undoable typing run.
        if typing
            && self
                .undo_stack
                .last()
                .is_some_and(|snap| snap.caret_after != insertion_caret)
        {
            self.policy.break_run();
        }
        self.invalidate_composition_session_snapshot();
        if !self.records_history {
            // Nothing is pushed for `Coalesce`, and the stacks stay empty.
            return StepDecision::Coalesce;
        }
        self.redo_stack.clear();
        let decision = self.policy.note_edit(typing);
        if self.transaction_has_snapshot() {
            StepDecision::Coalesce
        } else {
            decision
        }
    }

    fn transaction_has_snapshot(&self) -> bool {
        self.txn_floor
            .is_some_and(|floor| self.undo_stack.len() > floor)
    }

    /// Close a text edit opened by [`Self::begin_edit`]. `NewStep` finalizes
    /// and pushes the pre-edit snapshot (capped); `Coalesce` folds into the
    /// current step, advancing only its `caret_after` so redo lands at the
    /// run's end — NO new full snapshot is retained (the no-per-keystroke-
    /// clone contract).
    fn commit_step(
        &mut self,
        decision: StepDecision,
        pre_snap: Option<Snapshot>,
        caret_after: CaretPos,
    ) {
        match decision {
            StepDecision::NewStep => {
                let mut snap = pre_snap.expect("NewStep carries a pre-edit snapshot");
                snap.caret_after = caret_after;
                self.undo_stack.push(snap);
                self.cap_undo_stack();
            }
            StepDecision::Coalesce => {
                if let Some(last) = self.undo_stack.last_mut() {
                    last.caret_after = caret_after;
                }
            }
        }
    }

    /// Give back text capacity an edit left far beyond the text itself: a
    /// paragraph split keeps the whole pre-split buffer for the short head,
    /// and a replacement can over-reserve. Ordinary typing growth (at most
    /// double) stays below the threshold, so it never reallocates here.
    fn trim_spare_text(&mut self) {
        if self.text.capacity() > 2 * self.text.len() + 64 {
            self.text.shrink_to_fit();
        }
    }

    /// Stop recording undo steps and drop the recorded ones. For a string
    /// whose owner keeps the undo history itself (a document paragraph).
    pub(crate) fn stop_recording_history(&mut self) {
        if self.records_history {
            self.records_history = false;
            self.undo_stack = Vec::new();
            self.redo_stack = Vec::new();
        }
    }

    /// Number of recorded undoable steps. Bounded by the shared capacity cap.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redoable steps.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// End the live typing run (caret move / click / focus change): the next
    /// single-grapheme insertion opens a fresh undo step. No-op unless
    /// typing-run coalescing is enabled. Mirrors [`crate::DocHistory::break_run`].
    pub fn break_run(&mut self) {
        self.policy.break_run();
    }

    /// Enable or disable typing-run coalescing. Default OFF: each
    /// styled mutation is its own undo step (the historical per-edit
    /// snapshot-undo contract). When ON, consecutive single-grapheme
    /// insertions coalesce into one undo step until a structural edit, a
    /// [`Self::break_run`], or an undo/redo ends the run — matching
    /// [`crate::DocHistory`]'s `SnapshotSource::Text` coalescence. Turning it
    /// off also ends any live run.
    pub fn set_coalesce_typing(&mut self, on: bool) {
        self.coalesce_typing = on;
        if !on {
            self.policy.break_run();
        }
    }

    /// Invalidate any in-flight composition-session pre-snapshot when a DIRECT
    /// edit (`replace`/`replace_styled`/`set_style`) records its own undo
    /// entry while a composition is active. The direct edit's own undo entry
    /// now governs the document state; a later `commit_composition` must NOT
    /// also push the (now stale) session-level snapshot. No-op in the common
    /// case (`pre_composition` is `Some` only between a session's first
    /// `set_composition` and its `commit_composition`).
    fn invalidate_composition_session_snapshot(&mut self) {
        if self.composition.is_some() {
            self.pre_composition = None;
        }
    }
}

// Whether `pos` is itself a grapheme boundary (a small helper so the snapper
// can avoid moving an already-aligned boundary).

// ─────────────────────────────────────────────────────────────────────────
// TextModel — the §9.10 supertrait (plain-text caret/IME/find pipeline)
// ─────────────────────────────────────────────────────────────────────────
impl TextModel for StyledString {
    fn set_typing_edit(&mut self, typing: bool) -> bool {
        std::mem::replace(&mut self.coalesce_typing, typing)
    }

    fn break_typing_run(&mut self) {
        self.break_run();
    }

    fn len(&self) -> BytePos {
        BytePos(self.text.len())
    }

    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        Cow::Borrowed(&self.text[range.start.0..range.end.0])
    }

    // ── G16-seam widget funnel ──────────────────────────────────────
    // StyledString owns its history directly (`impl UndoableTextModel`
    // below), so it overrides the defaulted `TextModel::try_*` funnel
    // (see the trait rustdoc) like every history owner must.

    fn try_undo(&mut self) -> Option<CaretPos> {
        UndoableTextModel::undo(self)
    }

    fn try_redo(&mut self) -> Option<CaretPos> {
        UndoableTextModel::redo(self)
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
        self.replace_with_recorded_caret(range, with, None)
    }

    fn replace_recording_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        caret_before: CaretPos,
    ) -> Result<BytePos, TextError> {
        self.replace_with_recorded_caret(range, with, Some(caret_before))
    }

    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        // Capture the pre-composition snapshot the FIRST time a composition
        // becomes active (so `commit_composition` can build ONE undoable
        // record covering the whole composition session — not one per
        // keystroke). Mirrors EditHistory<M>::set_composition
        // (edit_history.rs:411-435). `pre_composition` stays set across the
        // per-keystroke `set_composition` calls of one session.
        if self.pre_composition.is_none() && self.composition.is_none() {
            let caret_before = self.byte_to_caret_pos(BytePos(range.start.min(self.text.len())));
            self.pre_composition = Some(self.snapshot(caret_before, caret_before));
        }
        let safe_range = crate::composition_range::replacement(
            self.composition.clone(),
            range,
            self.text.len(),
            |byte| self.text.is_char_boundary(byte),
        );
        let insert_style = self.typed_style(safe_range.clone());
        self.text.replace_range(safe_range.clone(), text);
        self.splice_runs(safe_range.start, safe_range.end, text.len(), insert_style);
        self.splice_objects(safe_range.start, safe_range.end, text.len());
        let new_range = safe_range.start..(safe_range.start + text.len());
        self.composition = Some(new_range);
        self.version = self.version.wrapping_add(1);
    }

    fn abort_composition(&mut self) {
        if let Some(snapshot) = self.pre_composition.take() {
            let state = snapshot.into_state();
            self.text = state.text;
            self.runs = state.runs;
            self.refresh_grapheme_runs();
            self.objects = state.objects;
            self.version = self.version.wrapping_add(1);
        }
        self.composition = None;
        self.policy.break_run();
    }

    fn commit_composition(&mut self) {
        if let Some(comp) = self.composition.clone() {
            self.composition = None;
            // Promote the whole composition session to ONE undoable unit:
            // push the pre-composition snapshot (captured when the session
            // began) with `caret_after` = the caret at the END of the
            // just-committed composed text. This gives a single `undo()` that
            // reverts the entire committed composition — matching the
            // EditHistory<M> contract (edit_history.rs:437-522) so
            // StyledString does not silently lose a committed composition to
            // undo. Per-keystroke `set_composition` calls deliberately did
            // NOT record undo.
            if let Some(mut snap) = self.pre_composition.take() {
                let caret_end = comp.end.min(self.text.len());
                snap.caret_after = self.byte_to_caret_pos(BytePos(caret_end));
                self.record_undo(snap);
            }
            self.version = self.version.wrapping_add(1);
        } else {
            // No active composition: discard any partial pre-composition
            // snapshot so a subsequent session starts fresh (a stray
            // `commit_composition` with no in-flight composition is a no-op,
            // mirroring EditHistory's else-arm at edit_history.rs:517-521).
            self.pre_composition = None;
        }
    }

    fn composition_range(&self) -> Option<Range<usize>> {
        self.composition.clone()
    }

    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(prev_boundary(&self.text, pos.0))
    }

    fn next_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(next_boundary(&self.text, pos.0))
    }

    fn version(&self) -> u64 {
        self.version
    }
}

impl StyledString {
    /// Owned style at `pos` (the run covering `pos`, or default). Internal
    /// (returns owned, not a reference, so it composes inside `&mut self`
    /// methods).
    /// The style of plain text that is typed, composed or pasted over
    /// `replaced`: that of the first character it replaces, at a caret that of
    /// the text before it, and at the start that of the first character.
    fn typed_style(&self, replaced: Range<usize>) -> RichStyle {
        if replaced.is_empty() && replaced.start > 0 {
            self.boundary_insertion_style(BytePos(replaced.start), BoundaryInsertionStyle::Active)
        } else {
            self.style_at_internal(replaced.start)
        }
    }

    fn style_at_internal(&self, pos: usize) -> RichStyle {
        let mut cursor = 0usize;
        for run in &self.runs {
            let run_end = cursor + run.len;
            if pos < run_end {
                return run.style.clone();
            }
            cursor = run_end;
        }
        self.default_style.clone()
    }

    /// Clamp an active composition range to valid post-edit bounds.
    fn clamp_composition(&mut self) {
        if let Some(comp) = self.composition.clone() {
            self.composition = Some(crate::composition_range::clamp(
                comp,
                self.text.len(),
                |byte| self.text.is_char_boundary(byte),
            ));
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// StyledTextModel — the §9.10 styled-run surface
// ─────────────────────────────────────────────────────────────────────────
impl StyledTextModel for StyledString {
    type Style = RichStyle;

    fn runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_> {
        let req_start = range.start.0.min(self.text.len());
        let req_end = range.end.0.min(self.text.len());
        let mut out: Vec<(Range<BytePos>, &RichStyle)> = Vec::new();
        let mut cursor = 0usize;
        for run in &self.grapheme_runs {
            let run_start = cursor;
            let run_end = cursor + run.len;
            cursor = run_end;
            if run_end <= req_start {
                continue;
            }
            if run_start >= req_end {
                break;
            }
            let clipped_start = run_start.max(req_start);
            let clipped_end = run_end.min(req_end);
            if clipped_end > clipped_start {
                out.push((BytePos(clipped_start)..BytePos(clipped_end), &run.style));
            }
        }
        Box::new(out.into_iter())
    }

    fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: Self::Style) -> BytePos {
        let start = range.start.0.min(self.text.len());
        let mut end = range.end.0.min(self.text.len());
        if end < start {
            end = start;
        }
        // Snap text-edit endpoints to char boundaries (replace_range
        // requires it); style/run boundaries are grapheme-snapped in
        // normalize_runs.
        let start = floor_char_boundary(&self.text, start);
        let end = floor_char_boundary(&self.text, end);
        // No-op guard: a degenerate empty replacement (delete nothing,
        // insert nothing) changes neither text nor runs. Early-return WITHOUT
        // snapshotting, recording undo, clearing the redo branch, or bumping
        // version — an inert edit must not burn an undo step or discard a
        // valid redo branch. Mirrors the `set_style` empty-range guard below
        // (the no-op-edit policy is consistent across both mutators).
        if start == end && text.is_empty() {
            return BytePos(start);
        }
        let caret_before = self.byte_to_caret_pos(BytePos(start));
        // D4 / A4-08: same coalescing policy as `TextModel::replace`. A
        // single-grapheme styled insertion coalesces; anything else opens a
        // new capped step.
        let typing = self.is_typing_insert(start, end, text);
        let decision = self.begin_edit(typing, self.byte_to_caret_pos(BytePos(start)));
        let pre_snap = match decision {
            StepDecision::NewStep => Some(self.snapshot(caret_before, caret_before)),
            StepDecision::Coalesce => None,
        };
        self.text.replace_range(start..end, text);
        self.trim_spare_text();
        self.splice_runs(start, end, text.len(), style);
        self.splice_objects(start, end, text.len());
        let new_end = start + text.len();
        let caret_after = self.byte_to_caret_pos(BytePos(new_end));
        self.commit_step(decision, pre_snap, caret_after);
        self.clamp_composition();
        self.version = self.version.wrapping_add(1);
        BytePos(new_end)
    }

    fn set_style(&mut self, range: Range<BytePos>, style: Self::Style) {
        let raw_start = range.start.0.min(self.text.len());
        let raw_end = range.end.0.min(self.text.len());
        if raw_end <= raw_start {
            return;
        }
        // Grapheme-snap the restyle endpoints OUTWARD so the styled span
        // covers whole clusters (no boundary splits a grapheme).
        let start = grapheme_floor(&self.text, raw_start);
        let end = grapheme_ceil(&self.text, raw_end);
        if end <= start {
            return;
        }
        let caret = self.byte_to_caret_pos(BytePos(start));
        let snap = self.snapshot(caret, caret);
        // Capture the pre-edit run list so a no-op restyle (the requested
        // span already carries `style`) can be detected and skipped. The
        // §9.10 trait doc declares `set_style` "idempotent" (styled_model.rs:77),
        // so a same-style restyle must not bump version or push a phantom undo
        // entry (a Cmd+Z that visibly does nothing) — matching the empty-range
        // and no-op-replace guards.
        let before_runs = self.runs.clone();
        self.restyle_range(start, end, style);
        if self.runs == before_runs {
            // Byte-identical run list → genuine no-op. Do NOT record undo,
            // clear the redo branch, or bump version.
            return;
        }
        self.invalidate_composition_session_snapshot();
        self.record_undo(snap);
        self.version = self.version.wrapping_add(1);
    }

    fn style_at(&self, pos: BytePos) -> &Self::Style {
        let target = pos.0;
        let mut cursor = 0usize;
        for run in &self.grapheme_runs {
            let run_end = cursor + run.len;
            if target < run_end {
                return &run.style;
            }
            cursor = run_end;
        }
        &self.default_style
    }

    fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle) -> Self::Style {
        let p = pos.0.min(self.text.len());
        match mode {
            BoundaryInsertionStyle::LeftRun => {
                // Style of the run immediately before the boundary.
                if p == 0 {
                    self.default_style.clone()
                } else {
                    self.style_at_internal(p - 1)
                }
            }
            BoundaryInsertionStyle::RightRun => {
                // Style of the run immediately after the boundary.
                self.style_at_internal(p)
            }
            // No separate "active caret style" state on the bare model — the
            // widget owns the just-toggled style; the model falls back to the
            // left run (left-bias), matching the typing convention. A link ends
            // where its text ends: what is typed there is not part of it.
            BoundaryInsertionStyle::Active => {
                if p == 0 {
                    return self.default_style.clone();
                }
                let mut style = self.style_at_internal(p - 1);
                if style.link.is_some()
                    && (p == self.text.len() || self.style_at_internal(p).link != style.link)
                {
                    style.link = None;
                }
                style
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// UndoableTextModel — style-aware snapshot undo (shape (a), CRATES #17)
// ─────────────────────────────────────────────────────────────────────────
impl UndoableTextModel for StyledString {
    fn begin_transaction(&mut self) {
        // Open (or re-enter) a transaction. The documented contract
        // (`UndoableTextModel::begin_transaction`) is: edits between
        // begin/commit collapse into ONE undo step, nesting-aware. The
        // snapshot model keeps only the first pre-edit snapshot while edits
        // update its final caret checkpoint. The FIRST begin captures the
        // current `undo_stack` length as the transaction floor — the
        // snapshot recorded by the first edit inside the transaction lands
        // at `floor` and holds the pre-transaction `(text, runs)` state, so
        // a single later `undo()` reverts the whole transaction.
        if self.txn_depth == 0 {
            self.policy.break_run();
            self.txn_floor = Some(self.undo_stack.len());
        }
        self.txn_depth += 1;
    }

    fn commit_transaction(&mut self) {
        if self.txn_depth == 0 {
            // Defensive: a stray commit with no open transaction is a no-op
            // (mirrors `EditHistory::commit_transaction`).
            return;
        }
        self.txn_depth -= 1;
        if self.txn_depth != 0 {
            // Innermost commit while still nested — no-op until the
            // outermost commit fires.
            return;
        }
        self.policy.break_run();
        let Some(floor) = self.txn_floor.take() else {
            return;
        };
        // Outermost commit — coalesce. Keep ONLY the snapshot at `floor`
        // (the pre-transaction state recorded by the transaction's first
        // edit) and drop every intermediate snapshot, so the whole
        // transaction is a single undo step. Carry the LAST snapshot's
        // `caret_after` onto the kept snapshot so a subsequent redo returns
        // the post-transaction caret rather than the first edit's.
        if self.undo_stack.len() > floor + 1 {
            let final_after = self
                .undo_stack
                .last()
                .map(|s| s.caret_after)
                .unwrap_or(CaretPos(0));
            self.undo_stack[floor].caret_after = final_after;
            self.undo_stack.truncate(floor + 1);
        }
        // D4 / A4-08: the transaction is now closed — re-enforce the cap that
        // was suspended while it was open (the collapsed step may leave the
        // stack one over the cap if it was already full pre-transaction).
        self.cap_undo_stack();
    }

    fn undo(&mut self) -> Option<CaretPos> {
        self.abort_composition();
        let snap = self.undo_stack.pop()?;
        // Push the CURRENT state onto redo (so redo can re-apply), carrying
        // the snapshot's caret pair so redo returns the original post-edit
        // caret.
        let redo_entry = Snapshot::new(
            SnapshotState {
                text: std::mem::take(&mut self.text),
                runs: std::mem::take(&mut self.runs),
                objects: std::mem::take(&mut self.objects),
            },
            snap.caret_before,
            snap.caret_after,
        );
        self.redo_stack.push(redo_entry);
        // Restore the pre-edit state.
        let caret_before = snap.caret_before;
        let state = snap.into_state();
        self.text = state.text;
        self.runs = state.runs;
        self.refresh_grapheme_runs();
        self.objects = state.objects;
        // Clamp any active IME composition to the just-restored (shorter or
        // shifted) text. `undo` mutates `self.text` out from under the
        // composition marker exactly like `replace`/`replace_styled` do — and
        // those clamp (styled_string.rs replace:498, replace_styled). Without
        // this, a type→compose→Cmd+Z leaves `composition_range()` past the end
        // of the restored text, so the next consumer that slices it
        // (`text_slice` / the IME preedit-underline render) panics. (CRIT
        // Bug-1.)
        self.clamp_composition();
        // D4 / A4-08: an undo ends any live typing run.
        self.policy.note_restore();
        self.version = self.version.wrapping_add(1);
        self.debug_assert_invariants();
        Some(caret_before)
    }

    fn redo(&mut self) -> Option<CaretPos> {
        self.abort_composition();
        let snap = self.redo_stack.pop()?;
        // Push the current (pre-redo) state back onto undo.
        let undo_entry = Snapshot::new(
            SnapshotState {
                text: std::mem::take(&mut self.text),
                runs: std::mem::take(&mut self.runs),
                objects: std::mem::take(&mut self.objects),
            },
            snap.caret_before,
            snap.caret_after,
        );
        self.undo_stack.push(undo_entry);
        let caret_after = snap.caret_after;
        let state = snap.into_state();
        self.text = state.text;
        self.runs = state.runs;
        self.refresh_grapheme_runs();
        self.objects = state.objects;
        // Symmetric to `undo`: clamp an active composition to the re-applied
        // text so a `redo` that re-shrinks the document cannot leave the
        // composition marker dangling (CRIT Bug-1).
        self.clamp_composition();
        // D4 / A4-08: a redo ends any live typing run.
        self.policy.note_restore();
        self.version = self.version.wrapping_add(1);
        self.debug_assert_invariants();
        Some(caret_after)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Free char/grapheme boundary helpers
// ─────────────────────────────────────────────────────────────────────────

use crate::grapheme::{
    ceil_grapheme_boundary as grapheme_ceil, ceil_grapheme_boundary as next_or_self_grapheme,
    floor_char_boundary, floor_grapheme_boundary as grapheme_floor,
};

fn snap_style_runs(text: &str, runs: &mut [StyleRun], band: Option<Range<usize>>) {
    if runs.len() < 2 {
        return;
    }
    // Compute the boundary offsets (cumulative lengths) for the N-1
    // internal boundaries, snap each forward, then rebuild run lengths.
    let mut offsets = Vec::with_capacity(runs.len() - 1);
    let mut acc = 0usize;
    for r in &runs[..runs.len() - 1] {
        acc += r.len;
        offsets.push(acc);
    }
    // Snap each internal boundary forward to a grapheme boundary, keeping
    // boundaries non-decreasing (a snapped boundary may pass a later
    // unsnapped one; clamp the later one up to it).
    //
    // HARDENING NOTE (Phase 6 airtight pass): the `.max(prev_snapped)`
    // monotonic clamp is DEAD-DEFENSIVE. `next_boundary` is monotonic
    // non-decreasing, and `offsets` is already strictly increasing
    // (cumulative run lengths), so the snapped sequence is automatically
    // non-decreasing — a later boundary can never snap BELOW an earlier
    // one. The mutant that drops `.max(prev_snapped)` survives the whole
    // suite (no reachable partition exercises it). It is retained to keep
    // the snapper TOTAL for an arbitrary boundary list.
    let mut prev_snapped = 0usize;
    for off in offsets.iter_mut() {
        let want = (*off).max(prev_snapped);
        let snapped = if band
            .as_ref()
            .is_some_and(|band| want < band.start || want > band.end)
        {
            want
        } else if want >= text.len() {
            text.len()
        } else if text.is_char_boundary(want) && want == next_or_self_grapheme(text, want) {
            want
        } else {
            next_boundary(text, want.min(text.len()))
        };
        *off = snapped;
        prev_snapped = snapped;
    }
    // Rebuild run lengths from the snapped boundary offsets.
    let mut new_lens = Vec::with_capacity(runs.len());
    let mut last = 0usize;
    for &off in &offsets {
        new_lens.push(off.saturating_sub(last));
        last = off;
    }
    new_lens.push(text.len().saturating_sub(last));
    for (run, len) in runs.iter_mut().zip(new_lens) {
        run.len = len;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn g230_authored_source_copy_remints_objects_without_flattening_runs_or_copying_undo() {
        let mut original = StyledString::with_text(
            "styled",
            RichStyle {
                font_size: Some(31.0),
                bold: true,
                ..RichStyle::plain()
            },
        );
        let payload: Rc<dyn Any> = Rc::new(7_u32);
        let object = original.insert_object(BytePos(2), payload.clone());
        original.set_style(
            BytePos(2)..BytePos(5),
            RichStyle {
                italic: true,
                underline: true,
                ..RichStyle::plain()
            },
        );
        let mut copy = original.copied_source();
        assert_eq!(copy.as_str(), original.as_str());
        assert_eq!(copy.runs, original.runs);
        assert_eq!(copy.default_style, original.default_style);
        let (id, pos, kept) = copy.objects().next().unwrap();
        assert_ne!(id, object);
        assert_eq!(pos, BytePos(2));
        assert!(Rc::ptr_eq(&payload, &kept));
        assert!(copy.undo().is_none());
        copy.replace_styled(BytePos(0)..BytePos(1), "X", RichStyle::plain());
        assert_ne!(copy.as_str(), original.as_str());
        assert!(original.undo().is_some());
    }
    #[test]
    fn g230_empty_authored_source_copy_retains_insertion_defaults() {
        let original = StyledString::with_text(
            "",
            RichStyle {
                font_size: Some(31.0),
                underline: true,
                ..RichStyle::plain()
            },
        );
        let mut copy = original.copied_source();
        assert_eq!(copy.default_style, original.default_style);
        assert!(copy.objects().next().is_none());
        assert!(copy.undo().is_none());
        copy.replace_styled(BytePos(0)..BytePos(0), "X", copy.default_style.clone());
        assert_eq!(copy.style_at(BytePos(0)), &original.default_style);
    }

    use super::*;

    fn runs_vec(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
        m.runs_in(BytePos(0)..m.len())
            .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
            .collect()
    }

    fn bold() -> RichStyle {
        RichStyle {
            bold: true,
            ..RichStyle::default()
        }
    }

    #[test]
    fn new_is_empty_no_runs() {
        let m = StyledString::new();
        assert_eq!(m.len(), BytePos(0));
        assert!(runs_vec(&m).is_empty());
    }

    #[test]
    fn replace_styled_partitions_and_returns_end() {
        let mut m = StyledString::new();
        let end = m.replace_styled(BytePos(0)..BytePos(0), "hello", RichStyle::default());
        assert_eq!(end, BytePos(5));
        assert_eq!(m.as_str(), "hello");
        let runs = runs_vec(&m);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, 0..5);
    }

    #[test]
    fn adjacent_same_style_runs_coalesce() {
        let mut m = StyledString::new();
        m.replace_styled(BytePos(0)..BytePos(0), "ab", RichStyle::default());
        m.replace_styled(BytePos(2)..BytePos(2), "cd", RichStyle::default());
        // Both default-styled adjacent inserts must coalesce into ONE run.
        assert_eq!(
            runs_vec(&m).len(),
            1,
            "adjacent equal-style runs must merge"
        );
    }

    #[test]
    fn distinct_styles_stay_separate() {
        let mut m = StyledString::new();
        m.replace_styled(BytePos(0)..BytePos(0), "ab", RichStyle::default());
        m.replace_styled(BytePos(2)..BytePos(2), "CD", bold());
        let runs = runs_vec(&m);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].1, RichStyle::default());
        assert_eq!(runs[1].1, bold());
    }

    #[test]
    fn set_style_then_revert_coalesces_back() {
        let mut m = StyledString::with_text("hello", RichStyle::default());
        m.set_style(BytePos(1)..BytePos(3), bold());
        assert_eq!(runs_vec(&m).len(), 3, "h|el|lo split into 3 runs");
        // Re-set to default → all three merge back into one.
        m.set_style(BytePos(0)..BytePos(5), RichStyle::default());
        assert_eq!(
            runs_vec(&m).len(),
            1,
            "fully-default restyle must coalesce to a single run (no empty/dup runs)"
        );
    }

    #[test]
    fn delete_leaves_no_empty_runs() {
        let mut m = StyledString::with_text("abcdef", RichStyle::default());
        m.set_style(BytePos(2)..BytePos(4), bold()); // ab|cd|ef
        assert_eq!(runs_vec(&m).len(), 3);
        // Delete the entire bold middle run.
        m.replace_styled(BytePos(2)..BytePos(4), "", RichStyle::default());
        let runs = runs_vec(&m);
        assert!(
            runs.iter().all(|(r, _)| r.end > r.start),
            "no zero-length runs"
        );
        assert_eq!(m.as_str(), "abef");
        assert_eq!(runs.len(), 1, "ab + ef coalesce (both default)");
    }

    #[test]
    fn style_aware_undo_restores_set_style_only_edit() {
        let mut m = StyledString::with_text("hello", RichStyle::default());
        let before = runs_vec(&m);
        m.set_style(BytePos(0)..BytePos(5), bold());
        assert_eq!(runs_vec(&m)[0].1, bold());
        // set_style made NO text change — only an EditHistory<GapBuffer> would
        // fail to revert this. The model's snapshot undo restores it.
        m.undo();
        assert_eq!(m.as_str(), "hello");
        assert_eq!(
            runs_vec(&m),
            before,
            "undo must restore the run list byte-identical"
        );
    }

    #[test]
    fn undo_redo_round_trips_text_and_style() {
        let mut m = StyledString::new();
        m.replace_styled(BytePos(0)..BytePos(0), "hi", bold());
        let after = runs_vec(&m);
        let text_after = m.as_str().to_string();
        m.undo();
        assert_eq!(m.as_str(), "");
        m.redo();
        assert_eq!(m.as_str(), text_after);
        assert_eq!(runs_vec(&m), after);
    }

    #[test]
    fn a_clone_shares_its_undo_steps_and_undoes_independently() {
        let mut m = StyledString::new();
        m.replace_styled(BytePos(0)..BytePos(0), "one", bold());
        m.replace_styled(BytePos(3)..BytePos(3), " two", bold());
        let mut copy = m.clone();
        // The copy holds the same steps without a second copy of their text.
        assert_eq!(copy.undo_stack.len(), 2);
        for (a, b) in m.undo_stack.iter().zip(&copy.undo_stack) {
            assert!(Rc::ptr_eq(&a.state, &b.state));
        }
        // Undoing in one leaves the other's text and steps as they were.
        copy.undo();
        copy.undo();
        assert_eq!(copy.as_str(), "");
        assert_eq!(m.as_str(), "one two");
        m.undo();
        assert_eq!(m.as_str(), "one");
        m.undo();
        assert_eq!(m.as_str(), "");
        m.redo();
        m.redo();
        copy.redo();
        assert_eq!(m.as_str(), "one two");
        assert_eq!(copy.as_str(), "one");
    }

    #[test]
    fn textmodel_replace_preserves_surrounding_style() {
        let mut m = StyledString::with_text("hello", bold());
        // Plain TextModel::replace inside a bold run must inherit bold.
        <StyledString as TextModel>::replace(&mut m, BytePos(2)..BytePos(2), "XY").unwrap();
        assert_eq!(m.as_str(), "heXYllo");
        let runs = runs_vec(&m);
        assert_eq!(
            runs.len(),
            1,
            "inserted text inherits the surrounding style"
        );
        assert_eq!(runs[0].1, bold());
    }

    #[test]
    fn runs_in_clips_to_requested_range() {
        let mut m = StyledString::with_text("hello", RichStyle::default());
        m.set_style(BytePos(1)..BytePos(3), bold());
        let clipped: Vec<_> = m
            .runs_in(BytePos(2)..BytePos(4))
            .map(|(r, _)| r.start.0..r.end.0)
            .collect();
        assert_eq!(clipped, vec![2..3, 3..4]);
    }

    #[test]
    fn style_at_reports_run_style_and_default_past_end() {
        let mut m = StyledString::with_text("ab", RichStyle::default());
        m.set_style(BytePos(0)..BytePos(1), bold());
        assert_eq!(*m.style_at(BytePos(0)), bold());
        assert_eq!(*m.style_at(BytePos(1)), RichStyle::default());
        // past end → default
        assert_eq!(*m.style_at(BytePos(2)), RichStyle::default());
    }
}
