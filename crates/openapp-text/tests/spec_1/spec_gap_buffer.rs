//! `GapBuffer` conformance spec — the centerpiece is a **differential
//! proptest** driving random edit scripts in lockstep against a contiguous
//! [`Reference`] model (the retired `impl TextModel for String`'s
//! semantics, with OWNED state — w5-90) and asserting observable
//! equivalence after every operation: `len` / `full_text` /
//! `text_slice` (+ the gap-honest `Cow` variants) / boundary walks /
//! caret conversions / `composition_range` / `replace` error parity /
//! version monotonicity.
//!
//! Boundary-walk parity notes:
//! - IN-RANGE, boundary-aligned positions are compared value-for-value
//!   inside the proptest.
//! - MID-CODEPOINT positions: the de-facto reference contract is a
//!   PANIC (`tests/cov_s3_boundary_contract_findings.rs` pins the
//!   doc-vs-code drift). Panic parity is asserted in the dedicated
//!   `catch_unwind` unit test below rather than inside the proptest
//!   (catching panics per proptest case would spam the panic hook and
//!   slow the runner).
//! - OUT-OF-RANGE positions: the reference impl `debug_assert!`s
//!   (panics under the test profile); same dedicated-test treatment.
//!
//! Also here: `EditHistory<GapBuffer>` smoke tests — the wrapper is
//! fully generic, so undo/redo/transactions/caret-restore must work
//! with ZERO wrapper changes.

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_text::{
    BytePos, CaretPos, EditHistory, GapBuffer, TextError, TextModel, UndoableTextModel,
};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────
// The contiguous reference model
// ─────────────────────────────────────────────────────────────────────

/// The lockstep oracle: one contiguous `String` plus OWNED composition and
/// version state — the semantics the retired `impl TextModel for String`
/// had, without its pointer-keyed thread-local sidecar (w5-90: a foreign type
/// cannot own that state, which is why the impl was retired).
#[derive(Clone, Debug, Default)]
struct Reference {
    text: String,
    composition: Option<std::ops::Range<usize>>,
    version: u64,
}

impl Reference {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }

    fn as_str(&self) -> &str {
        &self.text
    }
}

impl TextModel for Reference {
    fn len(&self) -> BytePos {
        BytePos(self.text.len())
    }

    fn text_slice(&self, range: std::ops::Range<BytePos>) -> std::borrow::Cow<'_, str> {
        std::borrow::Cow::Borrowed(&self.text[range.start.0..range.end.0])
    }

    fn replace(
        &mut self,
        range: std::ops::Range<BytePos>,
        with: &str,
    ) -> Result<BytePos, TextError> {
        let (start, end) = (range.start.0, range.end.0);
        if start > end
            || end > self.text.len()
            || !self.text.is_char_boundary(start)
            || !self.text.is_char_boundary(end)
        {
            return Err(TextError::InvalidByteRange);
        }
        self.text.replace_range(start..end, with);
        // Clamp an active composition onto the new content's char boundaries.
        if let Some(comp) = self.composition.clone() {
            let mut c_end = comp.end.min(self.text.len());
            while c_end > 0 && !self.text.is_char_boundary(c_end) {
                c_end -= 1;
            }
            let mut c_start = comp.start.min(c_end);
            while c_start > 0 && !self.text.is_char_boundary(c_start) {
                c_start -= 1;
            }
            self.composition = Some(c_start..c_end);
        }
        self.version += 1;
        Ok(BytePos(start + with.len()))
    }

    fn set_composition(&mut self, range: std::ops::Range<usize>, text: &str) {
        // A marked composition replaces the PREVIOUSLY marked range.
        let actual = self.composition.clone().unwrap_or(range);
        let safe = if actual.start <= actual.end
            && actual.end <= self.text.len()
            && self.text.is_char_boundary(actual.start)
            && self.text.is_char_boundary(actual.end)
        {
            actual
        } else {
            let mut start = actual.start.min(self.text.len());
            while start > 0 && !self.text.is_char_boundary(start) {
                start -= 1;
            }
            start..start
        };
        self.text.replace_range(safe.clone(), text);
        self.composition = Some(safe.start..safe.start + text.len());
        self.version += 1;
    }

    fn commit_composition(&mut self) {
        if self.composition.take().is_some() {
            self.version += 1;
        }
    }

    fn composition_range(&self) -> Option<std::ops::Range<usize>> {
        self.composition.clone()
    }

    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(openapp_text::grapheme::prev_boundary(&self.text, pos.0))
    }

    fn next_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(openapp_text::grapheme::next_boundary(&self.text, pos.0))
    }

    fn version(&self) -> u64 {
        self.version
    }
}

// ─────────────────────────────────────────────────────────────────────
// Strategy vocabulary
// ─────────────────────────────────────────────────────────────────────

/// Small replacement snippets: ASCII, multibyte Latin, CJK, emoji (incl.
/// a ZWJ family), combining marks, newlines, Cyrillic, empty.
fn snippet() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "",
        "a",
        "ab",
        "xyz",
        " ",
        "\n",
        "\u{00E9}",                                                     // é
        "e\u{0301}",                                                    // e + combining acute
        "\u{4F60}\u{597D}",                                             // 你好
        "\u{1F642}",                                                    // 🙂
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}", // ZWJ family
        "\u{043C}\u{0438}\u{0440}",                                     // мир
    ])
}

/// One scripted operation. Range endpoints arrive as raw selector
/// numbers; the runner snaps them onto the CURRENT document's char
/// boundaries (valid ops) or uses them raw (the invalid-replace probe).
#[derive(Debug, Clone)]
enum Op {
    Replace {
        a: usize,
        b: usize,
        text: &'static str,
    },
    /// Raw, un-snapped endpoints — frequently mid-codepoint or past the
    /// end. Both impls must agree on Ok/Err AND on the resulting text.
    RawReplace {
        start: usize,
        end: usize,
        text: &'static str,
    },
    SetComposition {
        a: usize,
        b: usize,
        text: &'static str,
    },
    CommitComposition,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (any::<usize>(), any::<usize>(), snippet())
            .prop_map(|(a, b, text)| Op::Replace { a, b, text }),
        2 => (0usize..64, 0usize..64, snippet())
            .prop_map(|(start, end, text)| Op::RawReplace { start, end, text }),
        2 => (any::<usize>(), any::<usize>(), snippet())
            .prop_map(|(a, b, text)| Op::SetComposition { a, b, text }),
        1 => Just(Op::CommitComposition),
    ]
}

/// Initial document: a few snippets concatenated.
fn initial_text() -> impl Strategy<Value = String> {
    prop::collection::vec(snippet(), 0..5).prop_map(|v| v.concat())
}

/// Char-boundary positions of `s` (always non-empty; contains 0).
fn boundaries(s: &str) -> Vec<usize> {
    (0..=s.len()).filter(|&i| s.is_char_boundary(i)).collect()
}

/// Snap a selector pair onto ordered char boundaries of `s`.
fn snap_range(s: &str, a: usize, b: usize) -> (usize, usize) {
    let bs = boundaries(s);
    let x = bs[a % bs.len()];
    let y = bs[b % bs.len()];
    (x.min(y), x.max(y))
}

// ─────────────────────────────────────────────────────────────────────
// Lockstep observation
// ─────────────────────────────────────────────────────────────────────

/// Full observable-equivalence sweep after an operation.
fn assert_equivalent(s: &Reference, gb: &GapBuffer) {
    // Length + content + halves coherence.
    let len = <Reference as TextModel>::len(s);
    prop_assert_eq_plain(gb.len() == len, "len diverged");
    assert_eq!(gb.full_text().as_ref(), s.as_str(), "full_text diverged");
    assert_eq!(
        format!("{}{}", gb.front(), gb.back()),
        s.as_str(),
        "halves do not concatenate to the text"
    );
    assert_eq!(gb.front().len() + gb.back().len(), s.as_str().len());
    assert_eq!(gb.is_empty(), <Reference as TextModel>::is_empty(s));

    // Composition parity.
    assert_eq!(
        gb.composition_range(),
        <Reference as TextModel>::composition_range(s)
    );

    // text_slice over a sweep of boundary pairs (+ Cow-variant honesty).
    let bs = boundaries(s.as_str());
    let fl = gb.front().len();
    for (i, &x) in bs.iter().enumerate().step_by(2) {
        for &y in bs.iter().skip(i).step_by(2) {
            let ours = gb.text_slice(BytePos(x)..BytePos(y));
            let theirs = <Reference as TextModel>::text_slice(s, BytePos(x)..BytePos(y));
            assert_eq!(
                ours.as_ref(),
                theirs.as_ref(),
                "text_slice({x}..{y}) diverged"
            );
            let within_one_half = y <= fl || x >= fl;
            assert_eq!(
                matches!(ours, std::borrow::Cow::Borrowed(_)),
                within_one_half,
                "Cow variant for {x}..{y} must be Borrowed iff within one half (front len {fl})"
            );
        }
    }

    // Boundary walks on every char boundary (aligned, in-range — the
    // de-facto reference contract; see module docs for the panic cases).
    for &p in &bs {
        assert_eq!(
            gb.next_boundary(BytePos(p)),
            <Reference as TextModel>::next_boundary(s, BytePos(p)),
            "next_boundary({p}) diverged"
        );
        assert_eq!(
            gb.prev_boundary(BytePos(p)),
            <Reference as TextModel>::prev_boundary(s, BytePos(p)),
            "prev_boundary({p}) diverged"
        );
    }

    // Caret conversions on EVERY byte 0..=len+2 (mid-codepoint and
    // past-the-end included — these clamp/snap, never panic) and every
    // USV index 0..=count+2 (clamp-to-end included).
    for byte in 0..=s.as_str().len() + 2 {
        assert_eq!(
            gb.byte_to_caret_pos(BytePos(byte)),
            <Reference as TextModel>::byte_to_caret_pos(s, BytePos(byte)),
            "byte_to_caret_pos({byte}) diverged"
        );
    }
    let usv_count = s.as_str().chars().count();
    for usv in 0..=usv_count + 2 {
        assert_eq!(
            gb.caret_pos_to_byte(CaretPos(usv)),
            <Reference as TextModel>::caret_pos_to_byte(s, CaretPos(usv)),
            "caret_pos_to_byte({usv}) diverged"
        );
    }
}

/// assert! with a plain message (helper so `assert_equivalent` reads
/// uniformly; not proptest-aware — panics propagate to the runner).
fn prop_assert_eq_plain(cond: bool, msg: &str) {
    assert!(cond, "{msg}");
}

proptest! {
    /// THE differential gate: random edit scripts in lockstep, full
    /// observable-equivalence sweep after every op, version strictly
    /// monotone across mutations, invalid replaces leave both untouched.
    #[test]
    fn gap_buffer_tracks_string_reference_under_random_edit_scripts(
        init in initial_text(),
        ops in prop::collection::vec(op(), 1..12),
    ) {
        // The reference owns its state (w5-90 retired the String impl,
        // whose pointer-keyed sidecar needed a pinned allocation here).
        let mut s = Reference::from(&init);
        let mut gb = GapBuffer::from(init);
        let mut last_version = gb.version();
        assert_equivalent(&s, &gb);

        for op in ops {
            let v_before = gb.version();
            let must_bump = match op {
                Op::Replace { a, b, text } => {
                    let (x, y) = snap_range(s.as_str(), a, b);
                    let r_s = <Reference as TextModel>::replace(
                        &mut s, BytePos(x)..BytePos(y), text);
                    let r_g = gb.replace(BytePos(x)..BytePos(y), text);
                    prop_assert!(r_g.is_ok(), "snapped replace must be valid");
                    prop_assert_eq!(r_s, r_g);
                    true
                }
                Op::RawReplace { start, end, text } => {
                    let before = s.clone();
                    let r_s = <Reference as TextModel>::replace(
                        &mut s, BytePos(start)..BytePos(end), text);
                    let r_g = gb.replace(BytePos(start)..BytePos(end), text);
                    let ok = r_g.is_ok();
                    prop_assert_eq!(&r_s, &r_g);
                    if !ok {
                        prop_assert_eq!(r_g, Err(TextError::InvalidByteRange));
                        // Failed replace must leave the buffer untouched.
                        let full = gb.full_text().into_owned();
                        prop_assert_eq!(full.as_str(), before.as_str());
                        prop_assert_eq!(s.as_str(), before.as_str());
                    }
                    ok
                }
                Op::SetComposition { a, b, text } => {
                    let (x, y) = snap_range(s.as_str(), a, b);
                    <Reference as TextModel>::set_composition(&mut s, x..y, text);
                    gb.set_composition(x..y, text);
                    true
                }
                Op::CommitComposition => {
                    let was_active = gb.composition_range().is_some();
                    <Reference as TextModel>::commit_composition(&mut s);
                    gb.commit_composition();
                    was_active
                }
            };
            // Version: strictly monotone across real mutations, frozen
            // otherwise (read-only sweeps below must not bump either).
            if must_bump {
                prop_assert!(gb.version() > v_before, "mutation must bump the version");
            } else {
                prop_assert_eq!(gb.version(), v_before, "non-mutation must not bump");
            }
            prop_assert!(gb.version() >= last_version);
            last_version = gb.version();

            assert_equivalent(&s, &gb);
            prop_assert_eq!(gb.version(), last_version, "read-only sweep bumped the version");
        }
    }

    /// From<String> / into_string round-trip under arbitrary content +
    /// a gap parked mid-document by an edit.
    #[test]
    fn from_string_into_string_round_trips(init in initial_text(), sel in any::<usize>()) {
        let gb = GapBuffer::from(init.clone());
        prop_assert_eq!(gb.into_string(), init.clone());
        // Park the gap somewhere via a no-op edit, then round-trip.
        let mut gb = GapBuffer::from(init.clone());
        let bs = boundaries(&init);
        let at = bs[sel % bs.len()];
        gb.replace(BytePos(at)..BytePos(at), "").unwrap();
        prop_assert_eq!(gb.into_string(), init);
    }
}

// ─────────────────────────────────────────────────────────────────────
// Panic-parity probes (kept OUT of the proptest — see module docs)
// ─────────────────────────────────────────────────────────────────────

/// Boundary walks on MID-CODEPOINT input: the reference impl SNAPS to
/// the enclosing cluster's boundary (2026-07-20 — `grapheme.rs` floors
/// mid-codepoint input to the char boundary, honoring the documented
/// "snaps forward to the cluster end"; it previously panicked inside
/// `GraphemeCursor`). `GapBuffer` must agree byte-for-byte — with the
/// gap parked both inside and outside the probed codepoint.
#[test]
fn mid_codepoint_boundary_queries_panic_like_the_reference() {
    let text = "a\u{4F60}b"; // 你 occupies bytes 1..4; bytes 2 and 3 are interior.
    let s = Reference::from(text);
    for park in [0usize, 1, 4, 5] {
        let mut gb = GapBuffer::from(text);
        gb.replace(BytePos(park)..BytePos(park), "").unwrap();
        for mid in [2usize, 3] {
            let s_next = <Reference as TextModel>::next_boundary(&s, BytePos(mid));
            let g_next = gb.next_boundary(BytePos(mid));
            assert_eq!(
                s_next, g_next,
                "next_boundary mid-codepoint snap parity (gap at {park}, pos {mid})"
            );
            assert_eq!(
                s_next,
                BytePos(4),
                "reference next_boundary must snap forward to the cluster END \
                 (gap at {park}, pos {mid})"
            );
            let s_prev = <Reference as TextModel>::prev_boundary(&s, BytePos(mid));
            let g_prev = gb.prev_boundary(BytePos(mid));
            assert_eq!(
                s_prev, g_prev,
                "prev_boundary mid-codepoint snap parity (gap at {park}, pos {mid})"
            );
            assert_eq!(
                s_prev,
                BytePos(1),
                "reference prev_boundary must snap back to the cluster START \
                 (gap at {park}, pos {mid})"
            );
        }
    }
}

/// Boundary walks PAST THE END: the reference `debug_assert!`s (panics
/// under the test profile); parity check via catch_unwind.
#[test]
fn out_of_range_boundary_queries_agree_with_the_reference() {
    let s = Reference::from("abc");
    let gb = GapBuffer::from("abc");
    let pos = BytePos(7);
    let s_next = catch_unwind(AssertUnwindSafe(|| {
        <Reference as TextModel>::next_boundary(&s, pos)
    }));
    let g_next = catch_unwind(AssertUnwindSafe(|| gb.next_boundary(pos)));
    match (s_next, g_next) {
        (Err(_), Err(_)) => {}
        (Ok(a), Ok(b)) => assert_eq!(a, b, "release-profile clamp parity"),
        (a, b) => panic!("out-of-range next_boundary parity broke: {a:?} vs {b:?}"),
    }
    let s_prev = catch_unwind(AssertUnwindSafe(|| {
        <Reference as TextModel>::prev_boundary(&s, pos)
    }));
    let g_prev = catch_unwind(AssertUnwindSafe(|| gb.prev_boundary(pos)));
    match (s_prev, g_prev) {
        (Err(_), Err(_)) => {}
        (Ok(a), Ok(b)) => assert_eq!(a, b, "release-profile clamp parity"),
        (a, b) => panic!("out-of-range prev_boundary parity broke: {a:?} vs {b:?}"),
    }
}

/// text_slice panic parity (out-of-bounds + mid-codepoint), gap mid-doc.
#[test]
fn text_slice_panic_parity_with_the_reference() {
    let text = "a\u{00E9}b"; // é at bytes 1..3
    let s = Reference::from(text);
    let mut gb = GapBuffer::from(text);
    gb.replace(BytePos(1)..BytePos(1), "").unwrap(); // gap at 1
    for range in [
        BytePos(0)..BytePos(2),
        BytePos(2)..BytePos(3),
        BytePos(0)..BytePos(9),
    ] {
        let r = range.clone();
        let s_out = catch_unwind(AssertUnwindSafe(|| {
            <Reference as TextModel>::text_slice(&s, r.clone()).into_owned()
        }));
        let g_out = catch_unwind(AssertUnwindSafe(|| {
            gb.text_slice(range.clone()).into_owned()
        }));
        match (s_out, g_out) {
            (Err(_), Err(_)) => {}
            (Ok(a), Ok(b)) => assert_eq!(a, b),
            (a, b) => panic!("text_slice({range:?}) panic parity broke: {a:?} vs {b:?}"),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// EditHistory<GapBuffer> — the wrapper is generic; zero changes needed
// ─────────────────────────────────────────────────────────────────────

#[test]
fn edit_history_over_gap_buffer_undo_restores_text_and_redo_reapplies() {
    let mut h = EditHistory::new(GapBuffer::from("hello"));
    h.replace(BytePos(0)..BytePos(1), "H").unwrap();
    assert_eq!(h.full_text().as_ref(), "Hello");
    assert_eq!(h.undo_depth(), 1);
    assert!(h.undo().is_some());
    assert_eq!(h.full_text().as_ref(), "hello");
    assert!(h.redo().is_some());
    assert_eq!(h.full_text().as_ref(), "Hello");
    assert!(h.redo().is_none());
}

#[test]
fn edit_history_over_gap_buffer_restores_caret_via_replace_with_caret() {
    let mut h = EditHistory::new(GapBuffer::from("base"));
    let (end, caret_after) = h
        .replace_with_caret(BytePos(4)..BytePos(4), "XYZ", CaretPos(4))
        .unwrap();
    assert_eq!(end, BytePos(7));
    assert_eq!(caret_after, CaretPos(7));
    assert_eq!(h.full_text().as_ref(), "baseXYZ");
    // Undo restores BOTH the text and the pre-edit caret checkpoint.
    assert_eq!(h.undo(), Some(CaretPos(4)));
    assert_eq!(h.full_text().as_ref(), "base");
    // Redo restores the post-edit caret checkpoint.
    assert_eq!(h.redo(), Some(CaretPos(7)));
    assert_eq!(h.full_text().as_ref(), "baseXYZ");
}

#[test]
fn edit_history_over_gap_buffer_transaction_groups_edits_into_one_undo_step() {
    let mut h = EditHistory::new(GapBuffer::from("hello"));
    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(1), "H").unwrap();
    h.replace(BytePos(1)..BytePos(2), "E").unwrap();
    h.commit_transaction();
    assert_eq!(h.full_text().as_ref(), "HEllo");
    assert_eq!(h.undo_depth(), 1);
    assert!(h.undo().is_some());
    assert_eq!(h.full_text().as_ref(), "hello");
}

#[test]
fn edit_history_over_gap_buffer_ime_commit_is_one_undoable_edit() {
    // Pitfall #7 parity with EditHistory<String>: in-flight compositions
    // record nothing; the commit records one transaction.
    let mut h = EditHistory::new(GapBuffer::from("hello"));
    h.set_composition(2..2, "ni");
    assert_eq!(h.full_text().as_ref(), "henillo");
    assert_eq!(h.undo_depth(), 0);
    h.commit_composition();
    assert_eq!(h.undo_depth(), 1);
    assert!(h.undo().is_some());
    assert_eq!(h.full_text().as_ref(), "hello");
}

#[test]
fn edit_history_over_gap_buffer_invalid_replace_records_nothing() {
    let mut h = EditHistory::new(GapBuffer::from("hello"));
    assert!(h.replace(BytePos(0)..BytePos(100), "X").is_err());
    assert_eq!(h.undo_depth(), 0);
    assert_eq!(h.full_text().as_ref(), "hello");
}
