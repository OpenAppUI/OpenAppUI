//! [`GapBuffer`] — a gap-buffer [`TextModel`] backend (a non-contiguous
//! impl, the kind the trait was designed for; a Rope-backed impl would fill
//! the same seam, this one uses the simpler two-chunk structure).
//!
//! # Storage invariant (load-bearing for every `unsafe` block below)
//!
//! The buffer is a single `Vec<u8>` with a **gap** `[gap_start, gap_end)`
//! of dead bytes. The bytes OUTSIDE the gap form two contiguous halves:
//!
//! - **front** = `buf[..gap_start]`
//! - **back**  = `buf[gap_end..]`
//!
//! and the logical document text is `front ++ back`. The maintained
//! invariant is: **each half is independently valid UTF-8, and the split
//! point between them (logical byte `gap_start`) is a char boundary of
//! the logical text.** Every mutation preserves it:
//!
//! - [`TextModel::replace`] validates both range endpoints as logical
//!   char boundaries BEFORE any byte moves, so moving the gap to
//!   `range.start` splits the halves at a char boundary, absorbing
//!   `range` into the gap removes whole codepoints, and the inserted
//!   `&str` is valid UTF-8 by construction.
//! - `set_composition` only splices ranges it has re-validated (or
//!   re-snapped) to char boundaries, mirroring the `String` impl.
//! - Gap growth inserts dead bytes INSIDE the gap only.
//!
//! Given the invariant, `str::from_utf8_unchecked` over either half is
//! sound — see the `// SAFETY:` comments at the three unsafe sites
//! ([`GapBuffer::front`], [`GapBuffer::back`], [`GapBuffer::into_string`]).
//! The invariant is proved by the property test
//! `tests/prop/prop_gap_buffer_utf8_halves_across_the_gap.rs` (random edits
//! over multibyte text; both RAW halves pass the checked `str::from_utf8`
//! after every step), and each read `debug_assert!`s the one fact an edit
//! could break — the gap splits at a char boundary — in O(1).
//!
//! Why not the checked conversion: the halves are read on every keystroke
//! (`replace` validates both endpoints through them, the snap loops read
//! them per step), and a checked read is O(half): measured at ~0.23 ms per
//! read for a 1 MB document and ~1.1 ms for 10 MB (`rustc -O` on the development Mac;
//! unsafe-cleanup lane-2 report), against ~2 ns unchecked.
//!
//! # Owned sidecar state
//!
//! `version` and the IME `composition` range are **owned fields** on the
//! struct. This is THE plain text model; `String` deliberately does not
//! implement `TextModel`: a foreign type has no fields to add, so such an
//! impl would route both through a thread-local keyed by the heap address — a
//! String dropped mid-composition would hand its marker to whatever String
//! next got the allocation (a load-dependent abort over someone else's text).
//!
//! # Boundary queries are chunked (no document materialization)
//!
//! `prev_boundary` / `next_boundary` drive
//! [`unicode_segmentation::GraphemeCursor`] in its **chunked** mode:
//! the cursor is fed the half containing the position and its
//! `NextChunk` / `PrevChunk` requests are answered with the other half.
//! A gap buffer is the minimal chunked case (exactly two chunks), and
//! the document is never materialized for a boundary walk. Observable
//! semantics match the `String` reference impl exactly — including the
//! de-facto "boundary-aligned input required" contract (mid-codepoint
//! input panics; see `tests/cov_s3_boundary_contract_findings.rs` for
//! the pinned doc-vs-code drift on the free functions).
//!
//! **`PreContext` requests take a seam-window fallback, NOT
//! `provide_context`.** The locked `unicode-segmentation` **1.12.0**
//! has a chunked-continuation bug in GB11 (`handle_emoji` restarts its
//! backward scan expecting a ZWJ at the top of every continuation
//! chunk, so an emoji ZWJ sequence whose Ext_Pict/ZWJ boundary
//! coincides with the chunk seam mis-decides — e.g. front `"👨"`,
//! back `"\u{200D}👩"` yields a spurious boundary; fixed upstream in
//! 1.13.x by threading `seen_zwj` through `GraphemeState::Emoji`).
//! Rather than trust the buggy continuation, any `PreContext(n)`
//! request restarts the query over ONE materialized window `[w, f)`
//! spanning the seam (grown on demand by `SEAM_WINDOW_STEP`-sized
//! steps), so the entire backward scan runs inside a single chunk and
//! no cross-chunk `provide_context` continuation is ever needed. The
//! window is bounded by the actual cluster lookback (a few bytes in
//! practice) — never the whole document, except the pathological
//! all-one-cluster document, where any correct walker must read that
//! much anyway.

use crate::caret::{BytePos, CaretPos};
use crate::error::TextError;
use crate::model::TextModel;
use core::fmt;
use core::ops::Range;
use std::borrow::Cow;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

/// Minimum extra gap capacity created when an insert outgrows the gap.
/// Amortizes repeated single-keystroke inserts at one location to O(1).
const MIN_GAP_GROW: usize = 64;

/// Growth step for the boundary-walk seam window (module docs: the
/// `PreContext` fallback that sidesteps unicode-segmentation 1.12.0's
/// chunked GB11 continuation bug). Big enough to cover any real-world
/// cluster in one or two steps; the window still widens unboundedly for
/// pathological inputs, so correctness never depends on the constant.
const SEAM_WINDOW_STEP: usize = 32;

/// Gap-buffer [`TextModel`]: `Vec<u8>` storage with a movable gap
/// `[gap_start, gap_end)`; logical text = [`front`](Self::front) `++`
/// [`back`](Self::back). See the module docs for the UTF-8-halves
/// invariant every method preserves.
///
/// # `Cow` behavior
///
/// [`TextModel::text_slice`] returns `Cow::Borrowed` whenever the
/// requested range lies entirely within one half, and `Cow::Owned` only
/// when it crosses the gap. Consequently the default
/// [`TextModel::full_text`] is automatically `Cow::Borrowed` whenever
/// the gap sits at either end of the buffer (front or back empty) —
/// e.g. immediately after [`From<String>`](Self::from) (gap at end) or
/// after a deletion at byte 0 (gap at start).
///
/// # Undo
///
/// `GapBuffer` carries no history; wrap in
/// [`EditHistory<GapBuffer>`](crate::EditHistory) (fully generic — zero
/// changes needed) for [`crate::UndoableTextModel`]. The
/// [`TextModel::replace_recording_caret`] default (ignore the caret,
/// forward to `replace`) is intentionally NOT overridden here; the
/// wrapper overrides it at its level.
#[derive(Clone)]
pub struct GapBuffer {
    /// Backing storage; bytes inside `[gap_start, gap_end)` are dead.
    buf: Vec<u8>,
    /// Gap start — also the byte length of the front half.
    gap_start: usize,
    /// Gap end (exclusive) — the back half starts here.
    gap_end: usize,
    /// Active IME composition range (LOGICAL byte offsets), if any.
    /// Owned field — see module docs (vs the `String` impl's
    /// thread-local sidecar).
    composition: Option<Range<usize>>,
    /// Monotonic change counter; bumped exactly where the `String`
    /// reference impl bumps (every `replace`, every `set_composition`,
    /// `commit_composition` only when a composition was active).
    version: u64,
}

impl GapBuffer {
    /// Empty buffer (no allocation until the first insert).
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            gap_start: 0,
            gap_end: 0,
            composition: None,
            version: 0,
        }
    }

    /// The front half — the logical text BEFORE the gap
    /// (`buf[..gap_start]`). Exposed (with [`back`](Self::back)) so
    /// tests can observe gap placement and `Cow` expectations honestly.
    pub fn front(&self) -> &str {
        debug_assert!(
            self.gap_splits_at_char_boundary(),
            "GapBuffer: the gap splits a codepoint"
        );
        // TESTED-BY: openapp-text::gap_buffer::tests::slice_within_either_half_is_borrowed_crossing_the_gap_is_owned
        // SAFETY: the storage invariant (module docs) — `buf[..gap_start]` is
        // one of the two UTF-8-valid halves: every splice validates or snaps
        // its range to logical char boundaries before moving bytes, and the
        // bytes it writes come from a `&str`. Proved by
        // `prop_gap_buffer_utf8_halves_across_the_gap`.
        unsafe { core::str::from_utf8_unchecked(&self.buf[..self.gap_start]) }
    }

    /// The back half — the logical text AFTER the gap (`buf[gap_end..]`).
    pub fn back(&self) -> &str {
        debug_assert!(
            self.gap_splits_at_char_boundary(),
            "GapBuffer: the gap splits a codepoint"
        );
        // TESTED-BY: openapp-text::gap_buffer::tests::slice_within_either_half_is_borrowed_crossing_the_gap_is_owned
        // SAFETY: the storage invariant (module docs) — `buf[gap_end..]` is the
        // other UTF-8-valid half (the gap's end is a char boundary of the
        // logical text). Proved by `prop_gap_buffer_utf8_halves_across_the_gap`.
        unsafe { core::str::from_utf8_unchecked(&self.buf[self.gap_end..]) }
    }

    /// Consume the buffer, returning the logical text as a `String`.
    /// Reuses the backing allocation (one memmove to close the gap; no
    /// copy of the whole text into a fresh allocation).
    pub fn into_string(mut self) -> String {
        // Close the gap: move it to the logical end, then drop the dead
        // tail. After `move_gap_to(len)` the entire text is contiguous
        // in `buf[..gap_start]`.
        let len = self.len_bytes();
        self.move_gap_to(len);
        // Checked while the gap still lies inside `buf` (the truncation below
        // drops it, leaving `gap_end` past the end).
        debug_assert!(
            self.gap_splits_at_char_boundary(),
            "GapBuffer: the gap splits a codepoint"
        );
        self.buf.truncate(self.gap_start);
        // TESTED-BY: openapp-text::gap_buffer::tests::from_string_into_string_round_trips_with_mid_buffer_gap
        // SAFETY: the storage invariant (module docs) — with the gap moved to
        // the end, `buf[..gap_start]` (the whole truncated Vec) is the front
        // half, which is valid UTF-8. Proved by
        // `prop_gap_buffer_utf8_halves_across_the_gap`.
        unsafe { String::from_utf8_unchecked(self.buf) }
    }

    /// The one fact an edit could break, in O(1): the gap splits the text at
    /// a char boundary — the front half ends on a complete codepoint and the
    /// back half does not open with a continuation byte. (Each half's
    /// interior is valid because every byte written into it came from a
    /// `&str`.)
    fn gap_splits_at_char_boundary(&self) -> bool {
        let front = &self.buf[..self.gap_start];
        let back = &self.buf[self.gap_end..];
        let continuation = |b: u8| b & 0xC0 == 0x80;
        if back.first().copied().is_some_and(continuation) {
            return false;
        }
        // Walk back over the last codepoint's continuation bytes to its lead.
        let tail = front
            .iter()
            .rev()
            .take(4)
            .take_while(|b| continuation(**b))
            .count();
        let Some(&lead) = front.len().checked_sub(tail + 1).map(|i| &front[i]) else {
            return tail == 0;
        };
        let width = match lead {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return false,
        };
        width == tail + 1
    }

    /// The two halves' raw bytes (`buf[..gap_start]`, `buf[gap_end..]`) —
    /// for the property test that checks them with the CHECKED
    /// `str::from_utf8`, never through the unchecked readers.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn raw_halves_for_test(&self) -> (&[u8], &[u8]) {
        (&self.buf[..self.gap_start], &self.buf[self.gap_end..])
    }

    /// Logical byte length (`buf.len() - gap_len`).
    fn len_bytes(&self) -> usize {
        self.buf.len() - (self.gap_end - self.gap_start)
    }

    /// Is `pos` a char boundary of the LOGICAL text? Mirrors
    /// `str::is_char_boundary`: `true` at 0 and at `len`, `false` past
    /// the end or mid-codepoint.
    fn is_logical_char_boundary(&self, pos: usize) -> bool {
        if pos < self.gap_start {
            self.front().is_char_boundary(pos)
        } else {
            // `pos == gap_start` maps to back offset 0 (always a
            // boundary); `pos > len` maps past `back.len()` (false).
            self.back().is_char_boundary(pos - self.gap_start)
        }
    }

    /// Move the gap so it starts at LOGICAL byte `pos` — a single
    /// `copy_within` memmove of the intervening bytes. `pos` must be a
    /// logical char boundary `<= len` (callers validate), which is what
    /// keeps both halves valid UTF-8 after the move.
    fn move_gap_to(&mut self, pos: usize) {
        debug_assert!(pos <= self.len_bytes(), "move_gap_to: pos out of bounds");
        debug_assert!(
            self.is_logical_char_boundary(pos),
            "move_gap_to: pos mid-codepoint"
        );
        use core::cmp::Ordering;
        match pos.cmp(&self.gap_start) {
            Ordering::Less => {
                // Shift `[pos, gap_start)` rightward to the gap's tail.
                let n = self.gap_start - pos;
                self.buf.copy_within(pos..self.gap_start, self.gap_end - n);
                self.gap_start = pos;
                self.gap_end -= n;
            }
            Ordering::Greater => {
                // Shift the first `n` back-half bytes leftward over the gap.
                let n = pos - self.gap_start;
                self.buf
                    .copy_within(self.gap_end..self.gap_end + n, self.gap_start);
                self.gap_start += n;
                self.gap_end += n;
            }
            Ordering::Equal => {}
        }
    }

    /// Splice: replace LOGICAL `range` with `with`, no validation — the
    /// caller guarantees `range` is in-bounds and char-boundary-aligned
    /// (this is exactly what preserves the UTF-8-halves invariant: the
    /// gap splits at `range.start`, absorbs whole codepoints, and `with`
    /// is valid UTF-8 by `&str` construction). Does NOT bump `version`.
    fn splice_unchecked(&mut self, range: Range<usize>, with: &str) {
        self.move_gap_to(range.start);
        // Absorb the removed bytes: after the move they sit immediately
        // after the gap, so widening `gap_end` deletes them.
        self.gap_end += range.end - range.start;
        let gap_len = self.gap_end - self.gap_start;
        if with.len() > gap_len {
            // Amortized growth: at least
            // `max(with.len(), MIN_GAP_GROW, len/8)` EXTRA dead bytes,
            // so repeated typing at one spot is O(1) amortized.
            let grow = with.len().max(MIN_GAP_GROW).max(self.len_bytes() / 8);
            let old_len = self.buf.len();
            self.buf.resize(old_len + grow, 0);
            // Shift the back half rightward to open the enlarged gap.
            self.buf
                .copy_within(self.gap_end..old_len, self.gap_end + grow);
            self.gap_end += grow;
        }
        self.buf[self.gap_start..self.gap_start + with.len()].copy_from_slice(with.as_bytes());
        self.gap_start += with.len();
    }

    /// Snap `pos` backward to the nearest logical char boundary.
    fn snap_back(&self, mut pos: usize) -> usize {
        while pos > 0 && !self.is_logical_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// Snap `pos` forward to the nearest logical char boundary (clamped
    /// to `len`).
    fn snap_fwd(&self, mut pos: usize) -> usize {
        let len = self.len_bytes();
        while pos < len && !self.is_logical_char_boundary(pos) {
            pos += 1;
        }
        pos.min(len)
    }

    /// Materialize logical `[range)` (both ends char boundaries) into an
    /// owned `String` — the seam-window fallback's working chunk.
    fn materialize(&self, range: Range<usize>) -> String {
        self.text_slice(BytePos(range.start)..BytePos(range.end))
            .into_owned()
    }

    /// Seam-window `next_boundary`: restart the query over a single
    /// materialized window so no cross-chunk `provide_context`
    /// continuation runs (the 1.12.0 GB11 continuation bug — module
    /// docs). `ctx_hint` is the byte offset the cursor's `PreContext`
    /// request asked for; the window starts at `min(pos, ctx_hint)` and
    /// widens backward on further `PreContext` / forward on `NextChunk`.
    fn next_boundary_windowed(&self, pos: usize, ctx_hint: usize) -> usize {
        let len = self.len_bytes();
        let mut w = self.snap_back(pos.min(ctx_hint));
        // Initial forward extent: past the seam (where a straddling
        // cluster continues), one growth step out.
        let mut f =
            self.snap_fwd(len.min(self.gap_start.max(pos).saturating_add(SEAM_WINDOW_STEP)));
        loop {
            let window = self.materialize(w..f);
            let mut cursor = GraphemeCursor::new(pos, len, true);
            match cursor.next_boundary(&window, w) {
                Ok(Some(b)) => return b,
                Ok(None) => return len,
                Err(GraphemeIncomplete::NextChunk) => {
                    if f >= len {
                        debug_assert!(false, "next_boundary: NextChunk past the document end");
                        return len;
                    }
                    f = self.snap_fwd(len.min(f.saturating_add(SEAM_WINDOW_STEP)));
                }
                Err(GraphemeIncomplete::PreContext(_)) => {
                    if w == 0 {
                        debug_assert!(false, "next_boundary: PreContext before byte 0");
                        return len;
                    }
                    w = self.snap_back(w.saturating_sub(SEAM_WINDOW_STEP));
                }
                Err(_) => {
                    debug_assert!(false, "next_boundary: unexpected GraphemeIncomplete");
                    return len;
                }
            }
        }
    }

    /// Seam-window `prev_boundary` — see
    /// [`next_boundary_windowed`](Self::next_boundary_windowed).
    fn prev_boundary_windowed(&self, pos: usize, ctx_hint: usize) -> usize {
        let len = self.len_bytes();
        let mut w = self.snap_back(pos.min(ctx_hint));
        // The window must also cover the codepoint following `pos` (the
        // cursor's is_boundary may need `cat_after`).
        let f = self.snap_fwd(len.min(pos.saturating_add(SEAM_WINDOW_STEP)));
        loop {
            let window = self.materialize(w..f);
            let mut cursor = GraphemeCursor::new(pos, len, true);
            match cursor.prev_boundary(&window, w) {
                Ok(Some(b)) => return b,
                Ok(None) => return 0,
                Err(GraphemeIncomplete::PrevChunk) | Err(GraphemeIncomplete::PreContext(_)) => {
                    if w == 0 {
                        debug_assert!(false, "prev_boundary: context requested before byte 0");
                        return 0;
                    }
                    w = self.snap_back(w.saturating_sub(SEAM_WINDOW_STEP));
                }
                Err(_) => {
                    debug_assert!(false, "prev_boundary: unexpected GraphemeIncomplete");
                    return 0;
                }
            }
        }
    }

    /// Chunked `next_boundary` walk. Mirrors
    /// [`crate::grapheme::next_boundary`]'s endpoint handling and
    /// fallbacks exactly, but feeds the cursor the two halves instead of
    /// a materialized document.
    fn next_boundary_bytes(&self, pos: usize) -> usize {
        let len = self.len_bytes();
        debug_assert!(
            pos <= len,
            "next_boundary: pos {} > text.len() {}",
            pos,
            len
        );
        if pos == len {
            return len;
        }
        // Mid-codepoint input floors to the char boundary first (parity
        // with the reference `grapheme::next_boundary` snap — the walk
        // then lands on the enclosing cluster's END, the documented
        // "snaps forward" behavior).
        let pos = self.snap_back(pos);
        let front = self.front();
        let back = self.back();
        let fl = front.len();
        let mut cursor = GraphemeCursor::new(pos, len, true);
        // The chunk containing `pos` (a position AT the seam belongs to
        // the back half for a forward walk).
        let (mut chunk, mut chunk_start) = if pos < fl { (front, 0) } else { (back, fl) };
        loop {
            match cursor.next_boundary(chunk, chunk_start) {
                Ok(Some(b)) => return b,
                Ok(None) => return len,
                Err(GraphemeIncomplete::NextChunk) => {
                    if chunk_start == fl {
                        // Already walking the final chunk — cannot occur
                        // (exhausting `back` means offset == len, which
                        // returns `Ok` above). Mirror grapheme.rs's
                        // debug-assert-and-saturate fallback.
                        debug_assert!(false, "next_boundary: NextChunk past the back half");
                        return len;
                    }
                    chunk = back;
                    chunk_start = fl;
                }
                // Backward context needed — take the seam-window
                // restart (never `provide_context`; module docs).
                Err(GraphemeIncomplete::PreContext(n)) => {
                    return self.next_boundary_windowed(pos, n)
                }
                Err(_) => {
                    debug_assert!(false, "next_boundary: unexpected GraphemeIncomplete");
                    return len;
                }
            }
        }
    }

    /// Chunked `prev_boundary` walk — see
    /// [`next_boundary_bytes`](Self::next_boundary_bytes).
    fn prev_boundary_bytes(&self, pos: usize) -> usize {
        let len = self.len_bytes();
        debug_assert!(
            pos <= len,
            "prev_boundary: pos {} > text.len() {}",
            pos,
            len
        );
        if pos == 0 {
            return 0;
        }
        // Mid-codepoint input snaps to the enclosing CLUSTER's start —
        // `prev(next(pos))`, parity with the reference
        // `grapheme::prev_boundary` (next lands on the cluster END; prev
        // of a boundary steps back exactly one cluster).
        if !self.is_logical_char_boundary(pos) {
            return self.prev_boundary_bytes(self.next_boundary_bytes(pos));
        }
        let front = self.front();
        let back = self.back();
        let fl = front.len();
        let mut cursor = GraphemeCursor::new(pos, len, true);
        // The chunk containing `pos` (a position AT the seam belongs to
        // the front half for a backward walk).
        let (mut chunk, mut chunk_start) = if pos > fl { (back, fl) } else { (front, 0) };
        loop {
            match cursor.prev_boundary(chunk, chunk_start) {
                Ok(Some(b)) => return b,
                Ok(None) => return 0,
                Err(GraphemeIncomplete::PrevChunk) => {
                    if chunk_start == 0 {
                        // Already walking the first chunk — cannot occur
                        // (exhausting `front` means offset == 0, which
                        // returns `Ok` above). Debug-assert-and-saturate.
                        debug_assert!(false, "prev_boundary: PrevChunk before the front half");
                        return 0;
                    }
                    chunk = front;
                    chunk_start = 0;
                }
                // Backward context needed — take the seam-window
                // restart (never `provide_context`; module docs).
                Err(GraphemeIncomplete::PreContext(n)) => {
                    return self.prev_boundary_windowed(pos, n)
                }
                Err(_) => {
                    debug_assert!(false, "prev_boundary: unexpected GraphemeIncomplete");
                    return 0;
                }
            }
        }
    }

    /// `char_indices` over the LOGICAL text (front, then back with
    /// offsets shifted by the front length) — the no-materialization
    /// walker behind the caret-conversion overrides.
    fn logical_char_indices(&self) -> impl Iterator<Item = (usize, char)> + '_ {
        let fl = self.gap_start;
        self.front()
            .char_indices()
            .chain(self.back().char_indices().map(move |(i, ch)| (i + fl, ch)))
    }
}

impl Default for GapBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl From<String> for GapBuffer {
    /// Reuses `s`'s allocation directly (`into_bytes`); the gap starts
    /// EMPTY at the end of the text, so the first insert-at-end grows it
    /// amortized and [`TextModel::full_text`] is `Cow::Borrowed`.
    fn from(s: String) -> Self {
        let buf = s.into_bytes();
        let n = buf.len();
        Self {
            buf,
            gap_start: n,
            gap_end: n,
            composition: None,
            version: 0,
        }
    }
}

impl From<&str> for GapBuffer {
    fn from(s: &str) -> Self {
        Self::from(s.to_owned())
    }
}

/// The logical text out, reusing the allocation ([`GapBuffer::into_string`]).
impl From<GapBuffer> for String {
    fn from(buffer: GapBuffer) -> Self {
        buffer.into_string()
    }
}

/// Text equality against a `str` — the logical text (front ++ back), so a
/// caller compares a plain model to a literal without materializing it.
impl PartialEq<str> for GapBuffer {
    fn eq(&self, other: &str) -> bool {
        let (front, back) = (self.front(), self.back());
        other.len() == front.len() + back.len()
            && other.is_char_boundary(front.len())
            && other[..front.len()] == *front
            && other[front.len()..] == *back
    }
}

impl PartialEq<&str> for GapBuffer {
    fn eq(&self, other: &&str) -> bool {
        *self == **other
    }
}

impl PartialEq<String> for GapBuffer {
    fn eq(&self, other: &String) -> bool {
        *self == **other
    }
}

impl fmt::Display for GapBuffer {
    /// Renders the LOGICAL text (front ++ back).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.front())?;
        f.write_str(self.back())
    }
}

impl fmt::Debug for GapBuffer {
    /// Shows the two halves and the physical gap bounds — honest about
    /// the structure (the logical text is `front ++ back`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GapBuffer")
            .field("front", &self.front())
            .field("back", &self.back())
            .field("gap", &(self.gap_start..self.gap_end))
            .field("composition", &self.composition)
            .field("version", &self.version)
            .finish()
    }
}

impl TextModel for GapBuffer {
    fn len(&self) -> BytePos {
        BytePos(self.len_bytes())
    }

    /// **Panics** exactly like `&str[range]` (trait contract): out of
    /// bounds or a non-char-boundary endpoint panics. `Cow::Borrowed`
    /// when the range lies within one half; `Cow::Owned` only when it
    /// crosses the gap (see the struct docs' `Cow` note — `full_text()`
    /// is therefore `Borrowed` whenever the gap sits at either end).
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        let (start, end) = (range.start.0, range.end.0);
        let len = self.len_bytes();
        assert!(
            start <= end && end <= len,
            "byte range {start}..{end} out of bounds of GapBuffer of length {len}"
        );
        assert!(
            self.is_logical_char_boundary(start) && self.is_logical_char_boundary(end),
            "byte range {start}..{end} does not lie on UTF-8 char boundaries"
        );
        let fl = self.gap_start;
        if end <= fl {
            Cow::Borrowed(&self.front()[start..end])
        } else if start >= fl {
            Cow::Borrowed(&self.back()[start - fl..end - fl])
        } else {
            let mut s = String::with_capacity(end - start);
            s.push_str(&self.front()[start..]);
            s.push_str(&self.back()[..end - fl]);
            Cow::Owned(s)
        }
    }

    fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
        let start = range.start.0;
        let end = range.end.0;
        // Validate BEFORE any byte moves (buffer untouched on Err) —
        // same conditions + order as the String reference impl.
        if start > end || end > self.len_bytes() {
            return Err(TextError::InvalidByteRange);
        }
        if !self.is_logical_char_boundary(start) || !self.is_logical_char_boundary(end) {
            return Err(TextError::InvalidByteRange);
        }
        // Validation guarantees both endpoints are logical char
        // boundaries, so the gap move + absorb + insert below preserve
        // the UTF-8-halves invariant (module docs).
        self.splice_unchecked(start..end, with);
        // Clamp any active composition range to the post-replace bounds
        // + char boundaries — mirrors the retired String impl's
        // composition-clamp-after-replace (an out-of-band replace must
        // not leave a stale past-the-end / mid-codepoint marker).
        if let Some(comp) = self.composition.clone() {
            self.composition = Some(crate::composition_range::clamp(
                comp,
                self.len_bytes(),
                |byte| self.is_logical_char_boundary(byte),
            ));
        }
        self.version = self.version.wrapping_add(1);
        Ok(BytePos(start + with.len()))
    }

    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        // Second-call invariant (P2.2 Pitfall #2): an already-marked
        // composition REPLACES THE PREVIOUSLY MARKED RANGE, not the
        // caller-supplied one. Semantics mirror the retired String impl exactly,
        // including the defensive re-snap of a stale/misaligned
        // carried-forward range.
        let safe_range = crate::composition_range::replacement(
            self.composition.clone(),
            range,
            self.len_bytes(),
            |byte| self.is_logical_char_boundary(byte),
        );
        // `safe_range` is validated/snapped to char boundaries above, so
        // the splice preserves the UTF-8-halves invariant.
        self.splice_unchecked(safe_range.clone(), text);
        self.composition = Some(safe_range.start..safe_range.start + text.len());
        self.version = self.version.wrapping_add(1);
    }

    fn commit_composition(&mut self) {
        // No-op (no version bump) when no composition is active —
        // mirrors the String impl.
        if self.composition.is_some() {
            self.composition = None;
            self.version = self.version.wrapping_add(1);
        }
    }

    fn composition_range(&self) -> Option<Range<usize>> {
        self.composition.clone()
    }

    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(self.prev_boundary_bytes(pos.0))
    }

    fn next_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(self.next_boundary_bytes(pos.0))
    }

    /// Override of the default: walks `front().char_indices()` then
    /// `back()` WITHOUT materializing the document (the default would
    /// call `text_slice(0..len)`, which is `Cow::Owned` whenever the gap
    /// sits mid-document). Observably identical to the default —
    /// including the documented clamp-to-end for an over-length `pos` —
    /// enforced by the differential proptest in
    /// `tests/spec_gap_buffer.rs`.
    fn caret_pos_to_byte(&self, pos: CaretPos) -> BytePos {
        let target_usv = pos.0;
        for (usv_count, (byte_idx, _ch)) in self.logical_char_indices().enumerate() {
            if usv_count == target_usv {
                return BytePos(byte_idx);
            }
        }
        // target_usv >= chars().count(): clamp to text end.
        BytePos(self.len_bytes())
    }

    /// Override of the default, materialization-free — see
    /// [`caret_pos_to_byte`](Self::caret_pos_to_byte). Preserves the
    /// documented **snap-toward-zero** rule exactly: only codepoints
    /// lying ENTIRELY before `target_byte` (`i + w <= target_byte`) are
    /// counted, so a mid-codepoint `pos` coerces to the START of its
    /// containing codepoint, never the end; and the documented
    /// clamp-to-end for `pos > len`.
    fn byte_to_caret_pos(&self, pos: BytePos) -> CaretPos {
        let target_byte = pos.0.min(self.len_bytes());
        let count = self
            .logical_char_indices()
            .take_while(|(byte_idx, ch)| byte_idx + ch.len_utf8() <= target_byte)
            .count();
        CaretPos(count)
    }

    fn version(&self) -> u64 {
        self.version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Assert the whole observable state against an expected logical
    /// text: length, full_text, Display, halves concatenation.
    fn assert_text(gb: &GapBuffer, expected: &str) {
        assert_eq!(gb.len(), BytePos(expected.len()));
        assert_eq!(gb.full_text().as_ref(), expected);
        assert_eq!(gb.to_string(), expected);
        assert_eq!(format!("{}{}", gb.front(), gb.back()), expected);
    }

    // ── mirrors of the retired String impl's test module ─────────────────────

    #[test]
    fn replace_inserts_at_position() {
        let mut gb = GapBuffer::from("hello");
        let end = gb.replace(BytePos(0)..BytePos(0), "X").unwrap();
        assert_text(&gb, "Xhello");
        assert_eq!(end, BytePos(1));
    }

    #[test]
    fn replace_full_range() {
        let mut gb = GapBuffer::from("abc");
        let end = gb.replace(BytePos(0)..BytePos(3), "WXYZ").unwrap();
        assert_text(&gb, "WXYZ");
        assert_eq!(end, BytePos(4));
    }

    #[test]
    fn replace_rejects_misaligned_range() {
        let mut gb = GapBuffer::from("\u{00E9}xy"); // "éxy" — é is 2 bytes
        let r = gb.replace(BytePos(0)..BytePos(1), "Z");
        assert_eq!(r, Err(TextError::InvalidByteRange));
        assert_text(&gb, "\u{00E9}xy");
    }

    #[test]
    fn replace_rejects_out_of_bounds_end() {
        let mut gb = GapBuffer::from("abc");
        let r = gb.replace(BytePos(0)..BytePos(10), "Z");
        assert_eq!(r, Err(TextError::InvalidByteRange));
        assert_text(&gb, "abc");
    }

    #[test]
    fn replace_rejects_inverted_range() {
        let mut gb = GapBuffer::from("abc");
        let inverted = core::ops::Range {
            start: BytePos(2),
            end: BytePos(1),
        };
        let r = gb.replace(inverted, "Z");
        assert_eq!(r, Err(TextError::InvalidByteRange));
        assert_text(&gb, "abc");
    }

    #[test]
    fn version_bumps_on_replace() {
        let mut gb = GapBuffer::from("hello");
        let v0 = gb.version();
        gb.replace(BytePos(0)..BytePos(1), "H").unwrap();
        assert!(gb.version() > v0);
    }

    #[test]
    fn version_bumps_on_same_content_replace() {
        // Byte-identical 'e'->'e': content unchanged, version MUST bump
        // (same distinguishing property as the String impl's rejection
        // of hash-of-content versioning).
        let mut gb = GapBuffer::from("hello");
        let v0 = gb.version();
        gb.replace(BytePos(1)..BytePos(2), "e").unwrap();
        assert_text(&gb, "hello");
        assert!(gb.version() > v0);
    }

    #[test]
    fn version_does_not_bump_on_text_slice() {
        let gb = GapBuffer::from("hello");
        let v0 = gb.version();
        let _ = gb.text_slice(BytePos(0)..BytePos(3));
        let _ = gb.text_slice(BytePos(1)..BytePos(4));
        assert_eq!(gb.version(), v0);
    }

    #[test]
    fn set_composition_marks_range_and_bumps_version() {
        let mut gb = GapBuffer::from("hello");
        let v0 = gb.version();
        gb.set_composition(2..2, "ni");
        assert!(gb.version() > v0);
        assert_eq!(gb.composition_range(), Some(2..4));
        assert_text(&gb, "henillo");
    }

    #[test]
    fn second_set_composition_replaces_previously_marked_range() {
        let mut gb = GapBuffer::from("hello");
        gb.set_composition(2..2, "ni");
        assert_text(&gb, "henillo");
        // Second call replaces the PREVIOUSLY MARKED range (2..4), not
        // the caller-supplied 2..2.
        gb.set_composition(2..2, "\u{4F60}\u{597D}");
        assert_text(&gb, "he\u{4F60}\u{597D}llo");
        assert_eq!(
            gb.composition_range(),
            Some(2..(2 + "\u{4F60}\u{597D}".len()))
        );
    }

    #[test]
    fn commit_composition_clears_range_and_bumps_version() {
        let mut gb = GapBuffer::from("hello");
        gb.set_composition(2..2, "ni");
        let v_with = gb.version();
        gb.commit_composition();
        assert_eq!(gb.composition_range(), None);
        assert!(gb.version() > v_with);
    }

    #[test]
    fn commit_composition_without_active_is_noop() {
        let mut gb = GapBuffer::from("hello");
        let v0 = gb.version();
        gb.commit_composition();
        assert_eq!(gb.version(), v0);
        assert_eq!(gb.composition_range(), None);
    }

    #[test]
    fn composition_clamped_after_shrinking_replace() {
        // Mirror of the String impl's clamp-after-replace: mark 2..7,
        // then shrink the document under it.
        let mut gb = GapBuffer::from("hello");
        gb.set_composition(2..2, "ni");
        assert_eq!(gb.composition_range(), Some(2..4));
        gb.replace(BytePos(0)..BytePos(7), "a").unwrap();
        let comp = gb
            .composition_range()
            .expect("composition survives, clamped");
        assert!(comp.end <= gb.len().0);
        assert!(comp.start <= comp.end);
    }

    #[test]
    fn boundary_methods_walk_emoji_zwj_as_one_cluster() {
        let gb = GapBuffer::from("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}");
        let len = gb.len();
        assert_eq!(gb.next_boundary(BytePos(0)), len);
        assert_eq!(gb.prev_boundary(len), BytePos(0));
    }

    #[test]
    fn is_empty_default_impl_works() {
        assert!(GapBuffer::from("").is_empty());
        assert!(!GapBuffer::from("x").is_empty());
        assert!(GapBuffer::new().is_empty());
        assert!(GapBuffer::default().is_empty());
    }

    // ── gap-specific coverage ──────────────────────────────────────────

    /// Park the gap at logical byte `at` via a no-op empty replace.
    fn park_gap(gb: &mut GapBuffer, at: usize) {
        gb.replace(BytePos(at)..BytePos(at), "").unwrap();
    }

    #[test]
    fn slice_within_either_half_is_borrowed_crossing_the_gap_is_owned() {
        let mut gb = GapBuffer::from("hello world");
        park_gap(&mut gb, 6);
        assert_eq!(gb.front(), "hello ");
        assert_eq!(gb.back(), "world");
        // Entirely within the front half.
        assert!(matches!(
            gb.text_slice(BytePos(0)..BytePos(5)),
            Cow::Borrowed("hello")
        ));
        // Entirely within the back half.
        assert!(matches!(
            gb.text_slice(BytePos(6)..BytePos(11)),
            Cow::Borrowed("world")
        ));
        // Empty slice AT the seam stays borrowed.
        assert!(matches!(
            gb.text_slice(BytePos(6)..BytePos(6)),
            Cow::Borrowed("")
        ));
        // Crossing the gap materializes.
        let crossing = gb.text_slice(BytePos(3)..BytePos(9));
        assert!(matches!(crossing, Cow::Owned(_)));
        assert_eq!(crossing.as_ref(), "lo wor");
    }

    #[test]
    fn full_text_is_borrowed_when_the_gap_sits_at_either_end() {
        // Gap at end (fresh From<String>).
        let gb = GapBuffer::from("abc");
        assert!(matches!(gb.full_text(), Cow::Borrowed("abc")));
        // Gap at start (delete the first byte — the gap absorbs it and
        // stays at logical 0, so the whole text lives in the back half).
        let mut gb = GapBuffer::from("xabc");
        gb.replace(BytePos(0)..BytePos(1), "").unwrap();
        assert_eq!(gb.front(), "");
        assert!(matches!(gb.full_text(), Cow::Borrowed("abc")));
        // Gap mid-document: crossing → Owned.
        let mut gb = GapBuffer::from("abcd");
        park_gap(&mut gb, 2);
        assert!(matches!(gb.full_text(), Cow::Owned(_)));
        assert_eq!(gb.full_text().as_ref(), "abcd");
    }

    #[test]
    fn edits_at_front_middle_and_end_track_a_string_mirror() {
        let mut gb = GapBuffer::from("The quick brown fox");
        let mut s = String::from("The quick brown fox");
        // (range, replacement) sequence exercising both gap directions.
        let script: &[(usize, usize, &str)] = &[
            (0, 3, "A"),                // front shrink
            (2, 7, "\u{00E9}\u{00E9}"), // middle, multibyte
            (0, 0, "zz"),               // front insert
            (5, 5, "MID"),              // middle insert (gap moves right)
            (1, 2, ""),                 // deletion (gap moves left)
        ];
        for &(a, b, w) in script {
            let r1 = gb.replace(BytePos(a)..BytePos(b), w);
            // The reference: plain `str` splicing, refused exactly where
            // `&str` indexing would panic (a misaligned or reversed range).
            let aligned = a <= b && b <= s.len() && s.is_char_boundary(a) && s.is_char_boundary(b);
            if aligned {
                s.replace_range(a..b, w);
                assert_eq!(r1, Ok(BytePos(a + w.len())));
            } else {
                assert_eq!(r1, Err(crate::TextError::InvalidByteRange));
            }
            assert_text(&gb, &s);
        }
        // End-of-document append.
        let end = gb.len();
        gb.replace(end..end, "!").unwrap();
        s.push('!');
        assert_text(&gb, &s);
    }

    #[test]
    fn gap_grows_on_a_large_insert_and_stays_correct() {
        let mut gb = GapBuffer::from("ab");
        let big = "x".repeat(1000);
        gb.replace(BytePos(1)..BytePos(1), &big).unwrap();
        let expected = format!("a{big}b");
        assert_text(&gb, &expected);
        // Follow-up small inserts at the same spot reuse the grown gap.
        gb.replace(BytePos(1)..BytePos(1), "y").unwrap();
        assert_eq!(gb.len(), BytePos(expected.len() + 1));
    }

    #[test]
    fn boundary_queries_with_the_gap_parked_mid_zwj_cluster() {
        // Build "👨\u{200D}👩" (ONE extended grapheme cluster, 11 bytes)
        // via a targeted edit that leaves the gap INSIDE the cluster:
        // replace the "X" between the two emoji with a ZWJ.
        let mut gb = GapBuffer::from("\u{1F468}X\u{1F469}");
        gb.replace(BytePos(4)..BytePos(5), "\u{200D}").unwrap();
        assert_text(&gb, "\u{1F468}\u{200D}\u{1F469}");
        // The gap sits right after the inserted ZWJ — mid-cluster.
        assert_eq!(gb.front(), "\u{1F468}\u{200D}");
        assert_eq!(gb.back(), "\u{1F469}");
        // The chunked walker must cross the gap and treat the ZWJ
        // sequence as one cluster, matching the contiguous reference
        // (the grapheme walkers over one `str`).
        let s = String::from("\u{1F468}\u{200D}\u{1F469}");
        assert_eq!(gb.next_boundary(BytePos(0)), BytePos(11));
        assert_eq!(gb.prev_boundary(BytePos(11)), BytePos(0));
        assert_eq!(
            gb.next_boundary(BytePos(0)),
            BytePos(crate::grapheme::next_boundary(&s, 0))
        );
        assert_eq!(
            gb.prev_boundary(BytePos(11)),
            BytePos(crate::grapheme::prev_boundary(&s, 11))
        );
        // Gap parked BEFORE the ZWJ (other seam inside the cluster).
        let mut gb2 = GapBuffer::from("\u{1F468}\u{200D}\u{1F469}");
        park_gap(&mut gb2, 4);
        assert_eq!(gb2.front(), "\u{1F468}");
        assert_eq!(gb2.next_boundary(BytePos(0)), BytePos(11));
        assert_eq!(gb2.prev_boundary(BytePos(11)), BytePos(0));
        // Combining mark straddling the gap: "e" + U+0301.
        let mut gb3 = GapBuffer::from("e\u{0301}x");
        park_gap(&mut gb3, 1);
        assert_eq!(gb3.front(), "e");
        assert_eq!(gb3.next_boundary(BytePos(0)), BytePos(3));
        assert_eq!(gb3.prev_boundary(BytePos(3)), BytePos(0));
    }

    #[test]
    fn boundary_queries_match_string_for_every_gap_seam_in_a_zwj_family() {
        // Exhaustive seam sweep: an "a" + 4-person ZWJ family + "b"
        // document, the gap parked at EVERY char boundary, next/prev
        // probed at every char boundary — value-for-value against the
        // String reference. This is the gate that caught (and now pins
        // the fix for) the unicode-segmentation 1.12.0 chunked GB11
        // continuation bug (module docs: the seam-window fallback).
        let text = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}b";
        let s = String::from(text);
        let bounds: Vec<usize> = (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .collect();
        for &park in &bounds {
            let mut gb = GapBuffer::from(text);
            gb.replace(BytePos(park)..BytePos(park), "").unwrap();
            for &p in &bounds {
                assert_eq!(
                    gb.next_boundary(BytePos(p)),
                    BytePos(crate::grapheme::next_boundary(&s, p)),
                    "next_boundary({p}) diverged with the gap parked at {park}"
                );
                assert_eq!(
                    gb.prev_boundary(BytePos(p)),
                    BytePos(crate::grapheme::prev_boundary(&s, p)),
                    "prev_boundary({p}) diverged with the gap parked at {park}"
                );
            }
        }
    }

    #[test]
    fn from_string_into_string_round_trips_with_mid_buffer_gap() {
        let gb = GapBuffer::from(String::from("round trip"));
        assert_eq!(gb.into_string(), "round trip");
        // With the gap mid-document (the memmove-then-truncate path).
        let mut gb = GapBuffer::from("round trip");
        park_gap(&mut gb, 5);
        assert_eq!(gb.front(), "round");
        assert_eq!(gb.into_string(), "round trip");
        // From<&str> constructor.
        let gb = GapBuffer::from("s");
        assert_eq!(gb.into_string(), "s");
        // Empty.
        assert_eq!(GapBuffer::new().into_string(), "");
    }

    #[test]
    fn debug_shows_halves_and_gap_bounds() {
        let mut gb = GapBuffer::from("ab");
        park_gap(&mut gb, 1);
        let dbg = format!("{gb:?}");
        assert!(dbg.contains("front"), "{dbg}");
        assert!(dbg.contains("back"), "{dbg}");
        assert!(dbg.contains("gap"), "{dbg}");
    }

    #[test]
    fn caret_conversion_overrides_match_the_defaults_with_gap_mid_document() {
        /// Implements only the required methods, so the caret conversions
        /// run the trait DEFAULTS over the same text.
        struct DefaultsOnly(GapBuffer);
        impl TextModel for DefaultsOnly {
            fn len(&self) -> BytePos {
                self.0.len()
            }
            fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
                self.0.text_slice(range)
            }
            fn replace(&mut self, range: Range<BytePos>, with: &str) -> Result<BytePos, TextError> {
                self.0.replace(range, with)
            }
            fn set_composition(&mut self, range: Range<usize>, text: &str) {
                self.0.set_composition(range, text)
            }
            fn commit_composition(&mut self) {
                self.0.commit_composition()
            }
            fn composition_range(&self) -> Option<Range<usize>> {
                self.0.composition_range()
            }
            fn prev_boundary(&self, pos: BytePos) -> BytePos {
                self.0.prev_boundary(pos)
            }
            fn next_boundary(&self, pos: BytePos) -> BytePos {
                self.0.next_boundary(pos)
            }
            fn version(&self) -> u64 {
                self.0.version()
            }
        }
        // "aé你🙂b" — 1+2+3+4+1 bytes; park the gap between é and 你.
        let text = "a\u{00E9}\u{4F60}\u{1F642}b";
        let mut gb = GapBuffer::from(text);
        park_gap(&mut gb, 3);
        assert_eq!(gb.front(), "a\u{00E9}");
        let reference = DefaultsOnly(GapBuffer::from(text));
        for usv in 0..=7 {
            assert_eq!(
                gb.caret_pos_to_byte(CaretPos(usv)),
                reference.caret_pos_to_byte(CaretPos(usv)),
                "caret_pos_to_byte diverged at usv {usv}"
            );
        }
        for byte in 0..=text.len() + 2 {
            assert_eq!(
                gb.byte_to_caret_pos(BytePos(byte)),
                reference.byte_to_caret_pos(BytePos(byte)),
                "byte_to_caret_pos diverged at byte {byte}"
            );
        }
    }

    #[test]
    #[should_panic]
    fn text_slice_panics_out_of_bounds_like_str_indexing() {
        let gb = GapBuffer::from("abc");
        let _ = gb.text_slice(BytePos(0)..BytePos(4));
    }

    #[test]
    #[should_panic]
    fn text_slice_panics_mid_codepoint_like_str_indexing() {
        let gb = GapBuffer::from("\u{00E9}x");
        let _ = gb.text_slice(BytePos(1)..BytePos(3));
    }

    #[test]
    fn clone_is_independent() {
        let mut a = GapBuffer::from("shared");
        let b = a.clone();
        a.replace(BytePos(0)..BytePos(0), "un").unwrap();
        assert_text(&a, "unshared");
        assert_text(&b, "shared");
    }
}
