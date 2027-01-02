//! `TextModel` trait + the `UndoableTextModel` and `RangedTextAx`
//! extension-trait seams.
//!
//! The `replace` method returns
//! `Result<BytePos, TextError>` (`BytePos`, NOT `usize`;
//! see `replace` at line 101). The `Result` shape is load-bearing for
//! the `replace` fuzz target, which asserts no-panic on adversarial inputs
//! by reading `Err` rather than catching `panic!`.
//!
//! Concrete impls live in [`crate::gap_buffer`] ([`GapBuffer`](crate::GapBuffer),
//! the plain model with OWNED version / composition state),
//! [`crate::styled_string`] and [`crate::edit_history`]
//! ([`EditHistory<M>`](crate::edit_history::EditHistory) — the opt-in
//! undo wrapper). `String` is deliberately NOT a text model: a
//! foreign type cannot own its composition / version state.
//!
//! [`RangedTextAx`] is a trait seam only: nothing in the workspace
//! implements it.

use crate::caret::{BytePos, CaretPos};
use crate::error::TextError;
use core::ops::Range;
use std::borrow::Cow;

/// Edit-state trait every text model implements.
///
/// **Positions are [`BytePos`] byte offsets**, a newtype rather than a raw
/// `usize`, so byte counts and character counts cannot be mixed up; callers
/// needing a `usize` for arithmetic read `.0`. The positional methods —
/// `len`, `text_slice`, `replace`, `prev_boundary`, `next_boundary` — take
/// and return `BytePos` / `Range<BytePos>`. (The IME methods
/// `set_composition` / `composition_range` keep `Range<usize>`, the shape the
/// platform's input-method boundary hands over. The `RangedTextAx`
/// reading-mode seam likewise keeps raw `usize` positions.)
/// [`StyledTextModel`](crate::styled_model::StyledTextModel) builds on this
/// trait with the same concrete `BytePos` positions; there is no associated
/// `Pos` type.
///
/// **Concrete impls in this crate:**
/// - `impl TextModel for GapBuffer` — the plain model, no undo, owned
///   version / composition state (see [`crate::gap_buffer`]).
/// - `impl<M: TextModel> TextModel for EditHistory<M>` — delegating
///   wrapper that adds [`UndoableTextModel`] via
///   [`crate::edit_history::EditHistory`].
///
/// **The trait does NOT expose a whole-document `&str` accessor** because
/// ropes cannot honor that contract without materializing the entire
/// document. Use [`TextModel::text_slice`] with a byte range to read
/// content.
///
/// User-implementable: required `len`, `text_slice`, `replace`, `set_composition`, `commit_composition`, `composition_range`, `prev_boundary`, `next_boundary`, `version`; every other item has a default.
pub trait TextModel {
    /// Total length in bytes.
    ///
    /// Returns [`BytePos`] rather than `usize`; callers needing a `usize`
    /// for arithmetic read `.0`.
    fn len(&self) -> BytePos;

    /// Reports whether the model contains zero bytes (`len() == 0`).
    /// Default impl provided so callers don't need to spell out the
    /// `len()`-vs-`is_empty()` clippy preference.
    fn is_empty(&self) -> bool {
        self.len() == BytePos(0)
    }

    /// Borrow a byte range of text. Returns [`Cow`] so that:
    /// - String-backed models return a cheap `Cow::Borrowed` slice.
    /// - Rope-backed models return a materialized `Cow::Owned`
    ///   `String` built from chunk iteration.
    ///
    /// **Panics** if `range` is out of bounds OR not on a UTF-8 character
    /// boundary, matching the behavior of `&str[range]`. Callers wanting
    /// fallible behavior should validate `range` against [`TextModel::len`]
    /// and use [`TextModel::next_boundary`] / [`TextModel::prev_boundary`]
    /// to align before slicing. There is no fallible `try_text_slice`.
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str>;

    /// Replace a byte range with new text. Returns the new end position
    /// (`range.start + with.len()`) on success, or
    /// [`TextError::InvalidByteRange`] if `range` is malformed (`start >
    /// end`, `end > len`, or either endpoint not on a UTF-8 char
    /// boundary).
    ///
    /// An invalid range is reported as an `Err`
    /// ([`TextError::InvalidByteRange`]), never a panic, so adversarial input
    /// cannot crash the caller.
    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError>;

    /// **Caret-recording replace, for the IME path.**
    ///
    /// Like [`replace`](TextModel::replace), but records `caret_before` in
    /// the model's undo history so a later `undo` / `redo` restores the
    /// caret to the edit's insertion point. The keystroke edit path already
    /// does this through [`EditHistory::replace_with_caret`]; this trait
    /// method extends the same guarantee to the IME commit path, which
    /// reaches the model only as a `&mut dyn TextModel` and so cannot name
    /// `EditHistory` to call the inherent method directly.
    ///
    /// The DEFAULT impl ignores `caret_before` and forwards to
    /// [`replace`](TextModel::replace) — correct for models with no undo
    /// history, such as [`GapBuffer`](crate::GapBuffer). [`EditHistory`] overrides
    /// it to thread the caret into the recorded transaction; the widget's
    /// `Rc<RefCell<M>>` registry adapter forwards it to the inner model.
    ///
    /// Consumed by `Runtime::dispatch_ime_commit` (via
    /// `TextModelRegistry::ime_replace`) so undo/redo of an IME-committed
    /// edit no longer snaps the caret to byte 0.
    ///
    /// [`EditHistory::replace_with_caret`]: crate::EditHistory::replace_with_caret
    /// [`EditHistory`]: crate::EditHistory
    fn replace_recording_caret(
        &mut self,
        range: Range<BytePos>,
        with: &str,
        caret_before: CaretPos,
    ) -> Result<BytePos, TextError> {
        let _ = caret_before;
        self.replace(range, with)
    }

    /// Temporarily select typing-run coalescing for a user TextInput dispatch.
    /// Returns the previous mode, which the caller restores after the edit.
    /// Switching modes does not itself close the run: ordinary programmatic
    /// edits still classify as non-typing once the saved mode is restored.
    /// Models without history ignore this hook.
    fn set_typing_edit(&mut self, _typing: bool) -> bool {
        false
    }

    /// Close a user typing run after navigation, focus or pointer changes.
    fn break_typing_run(&mut self) {}

    /// **Widget-funnel undo (the G16-seam generalization).** Attempt an
    /// undo through the model's OWN edit history, if it has one. Returns
    /// the [`CaretPos`] the widget must install when a transaction was
    /// popped; `None` when the model has no undo capability OR its undo
    /// stack is empty (deliberately merged — widgets treat both as
    /// "nothing to undo", matching the pre-funnel downcast behavior).
    ///
    /// Undo stays an opt-in extension trait ([`UndoableTextModel`]) —
    /// this defaulted no-op does NOT move undo into the core contract.
    /// It exists because a widget generic over `M: TextModel` cannot
    /// name `EditHistory<Inner>` for an `Any` downcast (the widget knows
    /// `M`, not `Inner`), so the concrete-downcast pattern
    /// (`downcast_mut::<EditHistory<GapBuffer>>()`) silently no-ops for
    /// every OTHER history-bearing model (witness:
    /// `EditHistory<GapBuffer>` under `CodeArea` ⌘Z). Same precedent as
    /// [`replace_recording_caret`](Self::replace_recording_caret): the
    /// default is correct for history-less models; history owners
    /// override.
    ///
    /// Overriders: [`EditHistory`](crate::EditHistory) (delegates to
    /// [`UndoableTextModel::undo`]) and `StyledString`. **Forwarding
    /// wrappers (widget `RcRefCellModel` registry adapters) MUST forward
    /// these four methods explicitly** — a forwarding impl that omits
    /// them silently runs the no-op defaults (the `Box<dyn Widget>`
    /// forwarding-blanket lesson).
    fn try_undo(&mut self) -> Option<CaretPos> {
        None
    }

    /// Widget-funnel redo — contract mirrors [`try_undo`](Self::try_undo)
    /// (`Some(caret_after)` when a transaction was re-applied; `None` for
    /// no-history-or-empty-stack).
    fn try_redo(&mut self) -> Option<CaretPos> {
        None
    }

    /// The replacements the last undo or redo made, in the order it made them:
    /// the replaced byte range and the inserted length. Read it right after
    /// [`try_undo`](Self::try_undo) (`undone`) or [`try_redo`](Self::try_redo).
    /// Empty for a model that keeps no list.
    #[doc(hidden)]
    fn restored_splices(&self, undone: bool) -> Vec<(Range<usize>, usize)> {
        let _ = undone;
        Vec::new()
    }

    /// Widget-funnel transaction open — see [`try_undo`](Self::try_undo)
    /// for why this lives here. Returns `true` when the model HAS a
    /// history and a transaction was opened (the caller must balance with
    /// [`try_commit_transaction`](Self::try_commit_transaction));
    /// history-less models return `false` and the caller's edits run
    /// unbracketed (no undo to group).
    fn try_begin_transaction(&mut self) -> bool {
        false
    }

    /// Widget-funnel transaction close — the balancing half of
    /// [`try_begin_transaction`](Self::try_begin_transaction). Returns
    /// `true` when a history accepted the commit.
    fn try_commit_transaction(&mut self) -> bool {
        false
    }

    /// Set the IME composition (preedit) range to `text`. Replaces the
    /// previously marked range if [`composition_range`] is `Some`. The
    /// composition is committed via [`commit_composition`] or cancelled
    /// via `set_composition(range, "")` followed by no commit.
    ///
    /// **Second-call invariant**: if a composition
    /// is already marked (`composition_range().is_some()`), the second
    /// `set_composition(range, text)` REPLACES THE PREVIOUSLY MARKED
    /// RANGE (not the caller-supplied `range`) with the new `text`. This
    /// matches Skia / winit / NSTextInput semantics.
    ///
    /// [`composition_range`]: TextModel::composition_range
    /// [`commit_composition`]: TextModel::commit_composition
    fn set_composition(&mut self, range: Range<usize>, text: &str);

    /// Preflight the proposed marked replacement before any model/history/caret
    /// changes. The default preserves existing model behavior; registered editor
    /// adapters may refuse an opted-in budget through the same IME protocol.
    fn can_set_composition(&self, _range: &Range<usize>, _text: &str) -> bool {
        true
    }

    /// Commit the current IME composition. After this call,
    /// [`composition_range`] returns `None`. No-op if no composition is
    /// active.
    ///
    /// [`composition_range`]: TextModel::composition_range
    fn commit_composition(&mut self);

    /// Whether the existing composition can be committed synchronously now.
    /// Owned models default to ready; adapters over borrowed/shared storage
    /// must refuse while their actual mutation owner is unavailable.
    fn can_commit_composition(&self) -> bool {
        true
    }

    /// The byte range of the current IME composition, or `None`.
    fn composition_range(&self) -> Option<Range<usize>>;

    /// Abort the in-flight IME composition, restoring the model to its
    /// **pre-composition state** — INCLUDING any selection that
    /// composition-start replaced — and recording **NO undoable edit**.
    ///
    /// This is the composition-CANCEL primitive: the user pressed Escape in
    /// the candidate window, focus left the field, or the OS cleared the
    /// candidate list (empty preedit). Cancelling is NOT a user edit, so
    /// (a) the pre-composition buffer must come back and (b) nothing may
    /// land on an undo stack.
    ///
    /// It is deliberately NOT the same as `replace(composition_range, "")`
    /// followed by [`commit_composition`](Self::commit_composition): when a
    /// composition started over a SELECTION, `set_composition` already
    /// overwrote the selected text with the preedit, so deleting the preedit
    /// leaves the buffer EMPTY rather than restored — and the delete would
    /// itself be recorded as undoable, resurrecting the discarded preedit on
    /// the next undo.
    ///
    /// **Default impl — best-effort for models that do not snapshot
    /// pre-composition state** (e.g. a bare `GapBuffer`): drop the marked
    /// preedit (`replace(composition_range, "")`) and clear the marker. A
    /// bare plain model has no selection snapshot, so a selection the preedit
    /// overwrote cannot be recovered — `EditHistory<M>` is the predictable
    /// owner and OVERRIDES
    /// this to restore its snapshot and push nothing to the undo stack.
    ///
    /// No-op when no composition is active.
    fn abort_composition(&mut self) {
        if let Some(range) = self.composition_range() {
            let _ = self.replace(BytePos(range.start)..BytePos(range.end), "");
        }
        self.commit_composition();
    }

    /// Previous grapheme cluster boundary at or before `pos`, as a byte
    /// offset.
    fn prev_boundary(&self, pos: BytePos) -> BytePos;

    /// Next grapheme cluster boundary at or after `pos`, as a byte offset.
    fn next_boundary(&self, pos: BytePos) -> BytePos;

    /// Convert a USV-counted [`CaretPos`] to a UTF-8 [`BytePos`].
    ///
    /// Walks the model's text via [`text_slice`](Self::text_slice) (so
    /// this works for any UTF-8-backed `TextModel`, rope-backed ones
    /// included) and counts `char_indices()` boundaries until the USV
    /// count reaches `pos.0`. The returned [`BytePos`] is always char-
    /// boundary aligned (no mid-codepoint byte indices).
    ///
    /// # Complexity
    ///
    /// **O(n)** in `self.len()` — iterates `str::char_indices()` once.
    /// Nothing is cached between calls; for a field-sized text (under
    /// 100 chars) a call takes microseconds.
    ///
    /// # Out-of-range behavior (clamp-to-end)
    ///
    /// If `pos.0` is greater than or equal to the model's USV count
    /// (`self.text_slice(0..self.len()).chars().count()`), the method
    /// returns `BytePos(self.len().0)` — clamp-to-end, NOT a panic.
    /// This matches the `Caret::move_doc_end` convention of saturating
    /// over-length caret positions to the end of the model.
    ///
    /// # See also
    ///
    /// - [`byte_to_caret_pos`](Self::byte_to_caret_pos) — the inverse.
    fn caret_pos_to_byte(&self, pos: CaretPos) -> BytePos {
        // AP#10 RESERVED INNER-FIELD ACCESS: D2 conversion helper.
        let target_usv = pos.0;
        // Safety: self.len() is always char-boundary-aligned per
        // TextModel trait contract.
        let len = self.len();
        let text = self.text_slice(BytePos(0)..len);
        for (usv_count, (byte_idx, _ch)) in text.char_indices().enumerate() {
            if usv_count == target_usv {
                return BytePos(byte_idx);
            }
        }
        // Loop fell through: target_usv >= chars().count(). Clamp to
        // text end.
        len
    }

    /// Convert a UTF-8 [`BytePos`] to a USV-counted [`CaretPos`].
    ///
    /// Walks the model's text via [`text_slice`](Self::text_slice) and
    /// counts USVs until the byte index reaches (or exceeds) `pos.0`.
    ///
    /// # Complexity
    ///
    /// **O(n)** in `self.len()`, like
    /// [`caret_pos_to_byte`](Self::caret_pos_to_byte).
    ///
    /// # Snap-to-boundary policy (snap-toward-zero)
    ///
    /// If `pos.0` is NOT a UTF-8 char boundary (i.e., it lands mid-
    /// codepoint), the method **SNAPS TOWARD ZERO** — the returned
    /// `CaretPos` counts only the USVs whose start byte is strictly
    /// less than `pos.0`. Mid-codepoint byte indices are coerced to
    /// the start of the codepoint they fall inside, NEVER to the end.
    ///
    /// Rationale: snap-toward-zero is invertible-with-loss (round-trip
    /// via `caret_pos_to_byte` returns the snapped boundary, not the
    /// original mid-codepoint value); snap-toward-end would require
    /// additional state to distinguish "the user typed at byte 3
    /// mid-é" from "the user typed at byte 5 after-é", which the model
    /// does not keep. Snap-toward-zero is also consistent
    /// with [`text_slice`](Self::text_slice)'s boundary-aligned input
    /// contract: piping `byte_to_caret_pos(b)` → `caret_pos_to_byte(c)`
    /// → `text_slice(0..b')` never trips the panic-on-non-boundary
    /// guard because `b'` is always char-boundary-aligned.
    ///
    /// # Out-of-range behavior (clamp-to-end)
    ///
    /// If `pos.0 > self.len().0`, the method returns
    /// `CaretPos(self.text_slice(0..self.len()).chars().count())` —
    /// the total USV count of the model. Mirrors
    /// [`caret_pos_to_byte`](Self::caret_pos_to_byte)'s clamp-to-end
    /// behavior.
    ///
    /// # See also
    ///
    /// - [`caret_pos_to_byte`](Self::caret_pos_to_byte) — the inverse.
    fn byte_to_caret_pos(&self, pos: BytePos) -> CaretPos {
        // AP#10 RESERVED INNER-FIELD ACCESS: D2 conversion helper.
        // Safety: self.len() is always char-boundary-aligned per
        // TextModel trait contract.
        let len = self.len();
        let target_byte = pos.0.min(len.0);
        let text = self.text_slice(BytePos(0)..len);
        // Snap-toward-zero: count codepoints that lie ENTIRELY before
        // `target_byte`. A codepoint at byte `i` with UTF-8 width `w`
        // lies entirely before `target_byte` when `i + w <= target_byte`.
        //
        //   - If `target_byte` is on a char boundary, every codepoint
        //     with `i < target_byte` satisfies `i + w <= target_byte`
        //     (boundary), so the count is the USV index of the
        //     codepoint that STARTS at `target_byte` — the exact
        //     inverse of `caret_pos_to_byte`.
        //   - If `target_byte` falls mid-codepoint at byte `j` (where
        //     the containing codepoint occupies bytes `[i, i+w)` with
        //     `i < target_byte < i+w`), the containing codepoint is
        //     NOT counted (because `i + w > target_byte`); the count
        //     equals the USV index of the codepoint that
        //     `target_byte` falls inside, i.e. snap-toward-zero to the
        //     start of that codepoint.
        let count = text
            .char_indices()
            .take_while(|(byte_idx, ch)| byte_idx + ch.len_utf8() <= target_byte)
            .count();
        CaretPos(count)
    }

    /// Monotonic change counter bumped on every mutation
    /// (`replace`, `set_composition`, `commit_composition`). Read-only
    /// methods (`len`, `text_slice`, `composition_range`, the boundary
    /// pair) do NOT increment.
    ///
    /// Widgets store last-seen `version()` and invalidate when the
    /// current value differs — the minimum-viable signal for "did my
    /// text change?" without cloning. Wraps at `u64::MAX`; not applicable
    /// in practice (a u64 mutated 1 billion times per second takes 584
    /// years to wrap).
    fn version(&self) -> u64;

    /// Convenience: full document text. Default impl delegates to
    /// [`text_slice`](Self::text_slice). Implementations only override
    /// for performance (e.g. a rope that can serve a cached whole-document
    /// view). Returns [`Cow`] — never a contiguous `&str` — so rope-backed
    /// models never have to materialize a contiguous copy they do not hold.
    fn full_text(&self) -> Cow<'_, str> {
        self.text_slice(BytePos(0)..self.len())
    }
}

/// Undo support is an opt-in extension trait. `TextField` and `TextArea`
/// widgets require [`UndoableTextModel`]; callers using the plain
/// [`TextModel`] have no undo. Undo is a trait of its own, not a core
/// [`TextModel`] concern.
///
/// User-implementable: required `begin_transaction`, `commit_transaction`, `undo`, `redo`; every other item has a default.
pub trait UndoableTextModel: TextModel {
    /// Open a transaction. Edits between begin/commit collapse into one
    /// undo step. Nested `begin_transaction` calls are allowed; the
    /// innermost `commit_transaction` is a no-op until the outermost
    /// commit fires.
    fn begin_transaction(&mut self);

    /// Commit the current transaction. Innermost commit is a no-op when
    /// nesting is active; the outermost commit promotes the buffered
    /// edits to a single undoable step.
    fn commit_transaction(&mut self);

    /// Undo the last committed transaction.
    ///
    /// Cancel any active composition first, restoring its preedit snapshot without
    /// adding history, then undo the committed transaction. This applies even when
    /// the history is empty. A later IME commit must not resurrect cancelled state.
    ///
    /// Returns `Some(caret_before)` — the [`CaretPos`] the widget MUST install
    /// on its `Caret` signal — when a transaction was popped. Returns
    /// `None` if the undo stack was empty. The caret-aware contract
    /// matches every modern text editor (VS Code, Sublime, native
    /// macOS NSText*, Helix, Lapce, Zed): undo restores both the model
    /// state AND the caret position to immediately-before the popped
    /// transaction's first edit applied.
    ///
    /// Implementations recorded with the caret-unaware
    /// [`TextModel::replace`] forwarding impl return `Some(CaretPos(0))`
    /// as a sentinel; widget bodies that need the canonical caret-after
    /// call the caret-aware inherent method
    /// [`crate::EditHistory::replace_with_caret`] on the producing
    /// `EditHistory<M>` (see its rustdoc).
    fn undo(&mut self) -> Option<CaretPos>;

    /// Redo the last undone transaction.
    /// Cancel active composition first, as for [`Self::undo`].
    ///
    /// Returns `Some(caret_after)` — the [`CaretPos`] the widget MUST install
    /// — when a transaction was popped. Returns `None` if the redo
    /// stack was empty.
    fn redo(&mut self) -> Option<CaretPos>;
}

/// Ranged-text accessibility extension trait: paragraph, heading and line
/// ranges for screen-reader browse-mode navigation.
///
/// A seam only: nothing in the framework implements it, and it is not part of
/// the `openapp` umbrella. Text reaches assistive technology through the
/// accessibility tree the widgets publish.
pub trait RangedTextAx: TextModel {
    /// Return the byte range of the paragraph containing `pos`.
    fn paragraph_range_at(&self, pos: usize) -> Range<usize>;

    /// Return the byte range of the heading containing `pos`, if any.
    fn heading_range_at(&self, pos: usize) -> Option<Range<usize>>;

    /// Return the byte range of the line containing `pos`.
    fn line_range_at(&self, pos: usize) -> Range<usize>;

    /// Navigate forward N paragraphs from `pos`. Used by screen-reader
    /// browse-mode "next paragraph" / "previous paragraph" commands.
    fn next_paragraph(&self, pos: usize, n: i32) -> usize;

    /// Navigate forward N headings.
    fn next_heading(&self, pos: usize, n: i32) -> usize;
}

#[cfg(test)]
mod composition_history_transitions {
    use super::*;
    fn check<M: UndoableTextModel>(mut text: M) {
        text.replace(BytePos(3)..BytePos(3), "d").unwrap();
        text.set_composition(4..4, "X");
        assert!(text.undo().is_some());
        assert_eq!(text.text_slice(BytePos(0)..text.len()), "abc");
        assert_eq!(text.composition_range(), None);
        text.commit_composition();
        assert!(text.undo().is_none());
        text.set_composition(1..2, "YYY");
        assert!(text.redo().is_some());
        assert_eq!(text.text_slice(BytePos(0)..text.len()), "abcd");
        assert_eq!(text.composition_range(), None);
        text.commit_composition();
        text.undo();
        assert_eq!(text.text_slice(BytePos(0)..text.len()), "abc");
    }
    #[test]
    fn plain_and_styled_histories_cancel_preedit_before_restore() {
        check(crate::EditHistory::new(crate::GapBuffer::from("abc")));
        check(crate::StyledString::with_text(
            "abc",
            crate::RichStyle::plain(),
        ));
    }
    #[test]
    fn empty_history_still_cancels_composition_and_preserves_selected_text() {
        let mut text = crate::StyledString::with_text("abc", crate::RichStyle::plain());
        text.set_composition(1..2, "XYZ");
        assert_eq!(text.undo(), None);
        assert_eq!(text.as_str(), "abc");
        text.commit_composition();
        assert_eq!(text.undo_depth(), 0);
    }
}
