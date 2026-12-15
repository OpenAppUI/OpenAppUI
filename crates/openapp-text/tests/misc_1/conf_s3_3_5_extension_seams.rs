//! §3.5 TextModel-trait CONFORMANCE — the 2 EXTENSION-TRAIT SEAMS.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.5 → §9.1 (lines 3287–3328).
//! §9.1 declares two extension traits bounded on TextModel:
//!
//!   SEAM 1. `pub trait RangedTextAx: TextModel`  (§9.1:3287-3358)
//!           — browse-mode AX seam; doc asserts "v0.1 ships the trait
//!             *seam* only ... zero RangedTextAx impls in v0.1."
//!   SEAM 2. `pub trait UndoableTextModel: TextModel`  (§9.1:3309-3328)
//!           — opt-in undo; doc asserts String does NOT impl it, and
//!             EditHistory<M> DOES (caret-aware undo/redo per D4/SA64).
//!
//! Both seams GENUINELY CONFORM, so these tests are GREEN and assert the
//! doc-stated contract: the trait shapes exist and are bounded on
//! TextModel; UndoableTextModel's behavioral contract holds on
//! EditHistory; and RangedTextAx is implementable against the seam.

use openapp_text::{BytePos, EditHistory, GapBuffer, RangedTextAx, TextModel, UndoableTextModel};
use std::ops::Range;

// =====================================================================
// SEAM 1 — pub trait RangedTextAx: TextModel    (§9.1:3287-3358)
//   Doc: trait SHAPE only in v0.1 (zero impls in the workspace). Five
//   methods: paragraph_range_at, heading_range_at, line_range_at,
//   next_paragraph, next_heading — all with raw usize positions (the
//   reading-mode seam keeps raw usize, model.rs:35-36).
//
//   CONFORMANCE STRATEGY: a seam-shape contract is proven by showing the
//   trait exists, is bounded on TextModel, and an external type CAN
//   implement all five declared methods (a v0.4-style impl). If any
//   declared method were absent / renamed / had a different signature,
//   THIS test file would FAIL TO COMPILE — which the house treats as a
//   false red; so the seam is pinned structurally by a real impl below
//   that the compiler must accept, plus behavioral asserts on it.
// =====================================================================

/// A v0.4-shaped reference implementer of the §9.1 RangedTextAx seam over
/// a paragraph-split plain model (an owned `GapBuffer` since w5-90 retired
/// `impl TextModel for String`). Proves the seam's five-method shape + the
/// `: TextModel` supertrait bound are exactly as the doc declares.
struct DocModel(GapBuffer);

impl TextModel for DocModel {
    // Fully-qualified `<GapBuffer as TextModel>::…` delegation — bare
    // `self.0.len()` reads the same, spelled out for symmetry (-> BytePos),
    // not the trait method (-> BytePos).
    fn len(&self) -> BytePos {
        <GapBuffer as TextModel>::len(&self.0)
    }
    fn text_slice(&self, range: Range<BytePos>) -> std::borrow::Cow<'_, str> {
        <GapBuffer as TextModel>::text_slice(&self.0, range)
    }
    fn replace(
        &mut self,
        range: Range<BytePos>,
        with: &str,
    ) -> Result<BytePos, openapp_text::TextError> {
        <GapBuffer as TextModel>::replace(&mut self.0, range, with)
    }
    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        <GapBuffer as TextModel>::set_composition(&mut self.0, range, text)
    }
    fn commit_composition(&mut self) {
        <GapBuffer as TextModel>::commit_composition(&mut self.0)
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        <GapBuffer as TextModel>::composition_range(&self.0)
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        <GapBuffer as TextModel>::prev_boundary(&self.0, pos)
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        <GapBuffer as TextModel>::next_boundary(&self.0, pos)
    }
    fn version(&self) -> u64 {
        <GapBuffer as TextModel>::version(&self.0)
    }
}

impl RangedTextAx for DocModel {
    fn paragraph_range_at(&self, pos: usize) -> Range<usize> {
        // Paragraphs split on '\n'. Find the [start, end) around pos.
        let text = self.0.to_string();
        let start = text[..pos.min(text.len())]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let end = text[pos.min(text.len())..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(text.len());
        start..end
    }
    fn heading_range_at(&self, pos: usize) -> Option<Range<usize>> {
        let r = self.paragraph_range_at(pos);
        if self.0.to_string()[r.clone()].starts_with('#') {
            Some(r)
        } else {
            None
        }
    }
    fn line_range_at(&self, pos: usize) -> Range<usize> {
        // No soft-wrap model here, so a line == a paragraph.
        self.paragraph_range_at(pos)
    }
    fn next_paragraph(&self, pos: usize, n: i32) -> usize {
        let mut cur = self.paragraph_range_at(pos);
        let mut steps = n;
        while steps > 0 && cur.end < TextModel::len(&self.0).0 {
            cur = self.paragraph_range_at(cur.end + 1);
            steps -= 1;
        }
        cur.start
    }
    fn next_heading(&self, pos: usize, _n: i32) -> usize {
        let mut at = self.paragraph_range_at(pos).end + 1;
        while at < TextModel::len(&self.0).0 {
            if self.heading_range_at(at).is_some() {
                return self.paragraph_range_at(at).start;
            }
            at = self.paragraph_range_at(at).end + 1;
        }
        TextModel::len(&self.0).0
    }
}

#[test]
fn rangedtextax_seam_is_bounded_on_textmodel() {
    // The `: TextModel` supertrait bound is doc-asserted (§9.1:3287
    // `pub trait RangedTextAx: TextModel`). This generic fn only compiles
    // if the bound holds — and exercising both bound surfaces proves it.
    fn assert_supertrait<T: RangedTextAx>(m: &T) -> (BytePos, Range<usize>) {
        (m.len(), m.paragraph_range_at(0))
    }
    let m = DocModel(GapBuffer::from("alpha"));
    let (len, para) = assert_supertrait(&m);
    assert_eq!(len, BytePos(5));
    assert_eq!(
        para,
        0..5,
        "§9.1 RangedTextAx: TextModel — both surfaces reachable"
    );
}

#[test]
fn rangedtextax_paragraph_and_heading_queries_resolve() {
    // "# Title\nbody line\nmore" — paragraphs at 0, 8, 18.
    let m = DocModel(GapBuffer::from("# Title\nbody line\nmore"));
    assert_eq!(
        m.paragraph_range_at(2),
        0..7,
        "§9.1 paragraph_range_at must bound the paragraph containing pos"
    );
    assert_eq!(
        m.heading_range_at(2),
        Some(0..7),
        "§9.1 heading_range_at must report a '#'-led paragraph as a heading"
    );
    assert_eq!(
        m.heading_range_at(10),
        None,
        "§9.1 heading_range_at must report None for a non-heading paragraph"
    );
}

#[test]
fn rangedtextax_navigation_methods_advance() {
    let m = DocModel(GapBuffer::from("# Title\nbody line\nmore"));
    // next_paragraph from inside the first paragraph -> start of the 2nd.
    assert_eq!(
        m.next_paragraph(0, 1),
        8,
        "§9.1 next_paragraph(_, 1) must advance to the next paragraph start"
    );
    // next_heading: only the first paragraph is a heading; from pos 0
    // there is no LATER heading -> clamps to len().
    assert_eq!(
        m.next_heading(0, 1),
        TextModel::len(&m.0).0,
        "§9.1 next_heading must advance to the next heading (or clamp to end)"
    );
}

// =====================================================================
// SEAM 2 — pub trait UndoableTextModel: TextModel   (§9.1:3309-3328)
//   Doc: opt-in undo. String does NOT implement it (§9.1 "String itself
//   does NOT implement UndoableTextModel"); EditHistory<M> DOES.
//   undo()/redo() return Option<CaretPos> (D4/SA64): Some(caret) when a
//   transaction popped, None when the stack is empty.
// =====================================================================

#[test]
fn undoabletextmodel_is_bounded_on_textmodel() {
    fn assert_supertrait<T: UndoableTextModel>(m: &T) -> BytePos {
        m.len()
    }
    let eh = EditHistory::new(GapBuffer::from("abc"));
    assert_eq!(
        assert_supertrait(&eh),
        BytePos(3),
        "§9.1 UndoableTextModel: TextModel — supertrait bound holds for EditHistory"
    );
}

#[test]
fn undo_returns_none_when_stack_empty() {
    let mut eh = EditHistory::new(GapBuffer::from("abc"));
    assert_eq!(
        eh.undo(),
        None,
        "§9.1 undo() must return None when the undo stack is empty"
    );
}

#[test]
fn redo_returns_none_when_stack_empty() {
    let mut eh = EditHistory::new(GapBuffer::from("abc"));
    assert_eq!(
        eh.redo(),
        None,
        "§9.1 redo() must return None when the redo stack is empty"
    );
}

#[test]
fn undo_returns_some_caret_and_reverts_edit() {
    let mut eh = EditHistory::new(GapBuffer::from("hello"));
    eh.replace(BytePos(0)..BytePos(5), "bye").unwrap();
    assert_eq!(eh.text_slice(BytePos(0)..eh.len()), "bye");
    let popped = eh.undo();
    assert!(
        popped.is_some(),
        "§9.1 undo() must return Some(caret) when a transaction was popped"
    );
    assert_eq!(
        eh.text_slice(BytePos(0)..eh.len()),
        "hello",
        "§9.1 undo() must revert the model to the pre-transaction state"
    );
}

#[test]
fn redo_reapplies_the_undone_edit() {
    let mut eh = EditHistory::new(GapBuffer::from("hello"));
    eh.replace(BytePos(0)..BytePos(5), "bye").unwrap();
    eh.undo();
    let popped = eh.redo();
    assert!(
        popped.is_some(),
        "§9.1 redo() must return Some(caret) when it re-applies a transaction"
    );
    assert_eq!(
        eh.text_slice(BytePos(0)..eh.len()),
        "bye",
        "§9.1 redo() must re-apply the previously-undone transaction"
    );
}

#[test]
fn transaction_collapses_edits_into_one_undo_step() {
    // Doc (§9.1:3311-3314): edits between begin/commit collapse into ONE
    // undo step.
    let mut eh = EditHistory::new(GapBuffer::from(""));
    eh.begin_transaction();
    eh.replace(BytePos(0)..BytePos(0), "a").unwrap();
    eh.replace(BytePos(1)..BytePos(1), "b").unwrap();
    eh.commit_transaction();
    assert_eq!(eh.text_slice(BytePos(0)..eh.len()), "ab");
    // A SINGLE undo must revert BOTH edits (one collapsed step).
    eh.undo();
    assert_eq!(
        eh.text_slice(BytePos(0)..eh.len()),
        "",
        "§9.1 begin/commit_transaction must collapse multiple edits into ONE undo step"
    );
}
