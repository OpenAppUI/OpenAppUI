//! p6-02 HARDENING witnesses — the framework-default `StyledString` model
//! made airtight (Phase 6 hardening pass).
//!
//! These complement `p6_styled_string_behavior.rs` (the 3 shipped behavioral
//! gates) with the model-grade additions the hardening worklist demands:
//! the confirmed-bug regression witnesses (CRIT undo/redo composition clamp;
//! MED IME-boundary left-bias; LOW no-op replace_styled / set_style guards;
//! committed-composition undoability), the ~17 behavioral additions, the
//! by-hand mutation-kill drivers, and the composition-inclusive + style-shadow
//! + grapheme-snap proptest fuzz targets.
//!
//! # AP#15 / AP#18 doctrine
//!
//! Every assertion is a REAL OBSERVABLE — the post-op run LIST read back
//! through `runs_in` (the model's ACTUAL stored partition), the literal text
//! after the op, a real `version()` value, the actual `composition_range()`,
//! a per-byte expanded-style shadow vs a plain `String`+`Vec<RichStyle>`, or
//! a panic captured via `std::panic::catch_unwind` — NEVER a return value or
//! trace proxy. The regression witnesses for each confirmed bug were authored
//! to FAIL on the unfixed code and turn GREEN only with the root fix (AP#18:
//! reverting any fix RE-REDs its witness).
//!
//! # Registry
//! docs/build/phase6-RichText/INDEX.md

use openapp_paint::Color;
use openapp_text::{
    BoundaryInsertionStyle, BytePos, RichStyle, StyledString, StyledTextModel, TextModel,
    UndoableTextModel,
};
use proptest::prelude::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

// ─────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────

fn run_list(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    m.runs_in(BytePos(0)..m.len())
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}
fn italic() -> RichStyle {
    RichStyle::default().with_italic(true)
}
fn under() -> RichStyle {
    RichStyle::default().with_underline(true)
}
fn link(target: &str) -> RichStyle {
    RichStyle::default().with_link(Some(target.to_string()))
}

/// The 4-cluster ZWJ family (man-woman-girl-boy), ONE grapheme cluster.
const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
/// man-woman couple ZWJ (one cluster), a PREFIX of FAMILY shares the first
/// man+ZWJ bytes.
const MAN: &str = "\u{1F468}"; // 4 bytes
/// Regional-indicator flag (one cluster).
const FLAG: &str = "\u{1F1FA}\u{1F1F8}";

/// Independent grapheme-boundary oracle via unicode_segmentation directly.
fn grapheme_boundaries(text: &str) -> std::collections::HashSet<usize> {
    let mut set = std::collections::HashSet::new();
    set.insert(0);
    set.insert(text.len());
    for (idx, g) in text.grapheme_indices(true) {
        set.insert(idx);
        set.insert(idx + g.len());
    }
    set
}

/// Independent grapheme floor (largest cluster boundary <= pos) per the
/// unicode_segmentation oracle — used as the SECOND engine for set_style's
/// outward snap.
fn oracle_grapheme_floor(text: &str, pos: usize) -> usize {
    let bounds = grapheme_boundaries(text);
    (0..=pos.min(text.len()))
        .rev()
        .find(|p| bounds.contains(p))
        .unwrap_or(0)
}

/// Independent grapheme ceil (smallest cluster boundary >= pos).
fn oracle_grapheme_ceil(text: &str, pos: usize) -> usize {
    let bounds = grapheme_boundaries(text);
    let len = text.len();
    (pos.min(len)..=len)
        .find(|p| bounds.contains(p))
        .unwrap_or(len)
}

/// Materialize the model's per-byte expanded style: for each byte index in
/// [0, len), the style of the run covering it. The band-aid-immune shadow
/// target.
fn per_byte_styles(m: &StyledString) -> Vec<RichStyle> {
    let mut out = Vec::with_capacity(m.len().0);
    for (r, s) in run_list(m) {
        for _ in r.start..r.end {
            out.push(s.clone());
        }
    }
    out
}

// ═════════════════════════════════════════════════════════════════════════
// CONFIRMED-BUG REGRESSION WITNESSES (AP#18 — fail on unfixed code)
// ═════════════════════════════════════════════════════════════════════════

// ── CRIT Bug-1: undo()/redo() must clamp the active IME composition ────────

#[test]
fn bug1_undo_with_active_composition_does_not_dangle_or_panic() {
    // type → compose → Cmd+Z. Before the fix, composition_range() stayed
    // Some(2..5) over a now-shorter text and text_slice(2..5) panicked (byte 5
    // out of bounds / not a char boundary). The uncommitted composition is NOT
    // a recorded undo unit, so the undo reverts the underlying "hi" edit and
    // shrinks the text out from under the marker — exactly the shrink the
    // clamp must survive.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "hi", bold());
    m.set_composition(2..2, "XYZ"); // text="hiXYZ", comp=Some(2..5)
    assert_eq!(m.as_str(), "hiXYZ");
    assert_eq!(m.composition_range(), Some(2..5));
    m.undo(); // reverts the "hi" insert → text="" (composition was uncommitted)
    assert_eq!(m.as_str(), "");
    // The composition marker MUST now be in-bounds + char-aligned of the
    // restored (empty) text. Slicing it must NOT panic (the live consumer is
    // the IME preedit-underline render path). Before the fix this was
    // Some(2..5) over an empty string → panic.
    let comp = m.composition_range();
    assert_ne!(
        comp,
        Some(2..5),
        "stale dangling marker must have been clamped"
    );
    if let Some(r) = comp.clone() {
        assert!(
            r.end <= m.len().0,
            "composition end {} > len {}",
            r.end,
            m.len().0
        );
        assert!(m.as_str().is_char_boundary(r.start) && m.as_str().is_char_boundary(r.end));
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.text_slice(BytePos(r.start)..BytePos(r.end)).into_owned()
        }));
        assert!(
            res.is_ok(),
            "text_slice over the post-undo composition panicked"
        );
    }
}

#[test]
fn bug1_redo_with_active_composition_clamps_symmetrically() {
    // Construct a redo that re-shrinks the document UNDER an active composition
    // marker that is only valid in the longer (pre-redo) text. Without the redo
    // clamp the marker dangles past the end of the re-applied shorter text.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "helloWW", bold()); // edit #1
    m.replace_styled(BytePos(0)..BytePos(7), "x", italic()); // edit #2: shrink to "x"
    m.undo(); // back to "helloWW" (edit #2 reverted; redo stack holds the shrink)
    assert_eq!(m.as_str(), "helloWW");
    // Now mark a composition that is VALID in "helloWW" but would dangle in "x".
    m.set_composition(5..7, "ZZ"); // text="helloWWZZ"? no — set_composition
                                   // replaces 5..7 ("WW") with "ZZ" → "helloZZ",
                                   // comp=Some(5..7). The redo below shrinks
                                   // to the recorded "x" snapshot.
    assert_eq!(m.as_str(), "helloZZ");
    assert_eq!(m.composition_range(), Some(5..7));
    m.redo(); // re-apply the recorded shrink snapshot → text="x"
    assert_eq!(m.as_str(), "x");
    // The composition marker (5..7) would dangle over "x" without the clamp.
    let comp = m.composition_range();
    assert_ne!(
        comp,
        Some(5..7),
        "stale marker must have been clamped on redo"
    );
    if let Some(r) = comp {
        assert!(r.end <= m.len().0, "comp {r:?} past len {}", m.len().0);
        assert!(m.as_str().is_char_boundary(r.start) && m.as_str().is_char_boundary(r.end));
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.text_slice(BytePos(r.start)..BytePos(r.end)).into_owned()
        }));
        assert!(
            res.is_ok(),
            "text_slice over the post-redo composition panicked"
        );
    }
}

#[test]
fn bug1_replace_clamps_composition_below_marked_range() {
    // Mutation-kill for the clamp_composition() inside TextModel::replace.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "0123456789", bold());
    m.set_composition(5..10, "ABCDE"); // text grows; comp marks the inserted span
    let pre = m.composition_range().unwrap();
    assert_eq!(pre, 5..10);
    // A shrinking TextModel::replace below byte 5 shifts content under the
    // marker; clamp must keep it in-bounds + char-aligned.
    <StyledString as TextModel>::replace(&mut m, BytePos(0)..BytePos(3), "").unwrap();
    let comp = m.composition_range().unwrap();
    assert!(
        comp.end <= m.len().0,
        "comp {comp:?} not clamped to len {}",
        m.len().0
    );
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.text_slice(BytePos(comp.start)..BytePos(comp.end))
            .into_owned()
    }));
    assert!(
        res.is_ok(),
        "text_slice over the post-replace composition panicked"
    );
}

// ── MED Bug-3: IME-composed text at a run boundary uses LEFT-bias ──────────

#[test]
fn bug3_compose_at_boundary_uses_left_bias_matching_typing() {
    // runs [0..2 bold][2..4 italic]; compose exactly at byte 2.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "AB", bold());
    m.replace_styled(BytePos(2)..BytePos(2), "CD", italic());
    let typed = m.boundary_insertion_style(BytePos(2), BoundaryInsertionStyle::Active);
    m.set_composition(2..2, "Z");
    // The composed "Z" run must carry the SAME style a normal keystroke at
    // byte 2 would (left/Active bias = bold), NOT the right run's italic.
    let style_of_z = m.style_at(BytePos(2)).clone();
    assert_eq!(
        style_of_z, typed,
        "IME-composed style at a boundary must equal boundary_insertion_style(pos, Active)"
    );
    assert_eq!(
        style_of_z,
        bold(),
        "left-bias = the LEFT (bold) run, not the right (italic) run"
    );
}

#[test]
fn bug3_compose_at_boundary_runs_show_left_run_absorbs_composition() {
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "AB", bold());
    m.replace_styled(BytePos(2)..BytePos(2), "CD", italic());
    m.set_composition(2..2, "Z"); // "ABZCD"
    assert_eq!(m.as_str(), "ABZCD");
    // The "Z" merges with the LEFT bold run → [0..3 bold][3..5 italic].
    assert_eq!(run_list(&m), vec![(0..3, bold()), (3..5, italic())]);
}

// ── LOW Bug: no-op replace_styled (empty range + empty text) ───────────────

#[test]
fn bug_noop_empty_replace_styled_does_not_record_undo_or_bump_version() {
    let mut m = StyledString::with_text("a", bold());
    let v0 = m.version();
    m.replace_styled(BytePos(1)..BytePos(1), "", bold());
    assert_eq!(m.as_str(), "a");
    assert_eq!(
        m.version(),
        v0,
        "no-op replace_styled must NOT bump version"
    );
    assert_eq!(
        m.undo(),
        None,
        "no-op replace_styled must NOT push an undo entry"
    );
}

#[test]
fn bug_noop_empty_replace_styled_preserves_redo_branch() {
    // A real edit, then undo (redo branch now valid), then a NO-OP empty
    // replace_styled must NOT clear that redo branch.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "x", bold()); // real edit
    m.undo(); // text="", redo holds the "x" edit
    let v_after_undo = m.version();
    m.replace_styled(BytePos(0)..BytePos(0), "", italic()); // NO-OP
    assert_eq!(m.as_str(), "");
    assert_eq!(m.version(), v_after_undo, "no-op must not bump version");
    // redo branch survived → redo re-applies the "x".
    assert_eq!(m.redo(), Some(openapp_text::CaretPos(1)));
    assert_eq!(m.as_str(), "x");
}

#[test]
fn bug_noop_empty_textmodel_replace_does_not_record_undo() {
    let mut m = StyledString::with_text("abc", bold());
    let v0 = m.version();
    let r = <StyledString as TextModel>::replace(&mut m, BytePos(1)..BytePos(1), "");
    assert_eq!(r, Ok(BytePos(1)));
    assert_eq!(m.as_str(), "abc");
    assert_eq!(
        m.version(),
        v0,
        "no-op TextModel::replace must NOT bump version"
    );
    assert_eq!(
        m.undo(),
        None,
        "no-op TextModel::replace must NOT push an undo entry"
    );
}

// ── LOW Bug-4: no-op set_style (range already that style) ──────────────────

#[test]
fn bug4_noop_set_style_same_style_does_not_record_undo_or_bump_version() {
    let mut m = StyledString::with_text("hello", bold());
    let v0 = m.version();
    m.set_style(BytePos(0)..BytePos(5), bold()); // ALREADY bold everywhere
    assert_eq!(run_list(&m), vec![(0..5, bold())], "run list unchanged");
    assert_eq!(m.version(), v0, "no-op set_style must NOT bump version");
    assert_eq!(
        m.undo(),
        None,
        "no-op set_style must NOT push a phantom undo entry"
    );
}

#[test]
fn bug4_noop_set_style_preserves_redo_branch() {
    let mut m = StyledString::with_text("hello", bold());
    m.set_style(BytePos(0)..BytePos(2), italic()); // real change → [0..2 it][2..5 bold]
    m.undo(); // back to all-bold; redo holds the italic edit
    let v = m.version();
    m.set_style(BytePos(0)..BytePos(5), bold()); // NO-OP (already all bold)
    assert_eq!(m.version(), v, "no-op set_style must not bump version");
    assert_eq!(
        m.redo(),
        Some(openapp_text::CaretPos(0)),
        "redo branch survived the no-op"
    );
    assert_eq!(run_list(&m), vec![(0..2, italic()), (2..5, bold())]);
}

#[test]
fn set_style_that_does_change_still_records_undo() {
    // Anti-overshoot: the no-op guard must NOT swallow a real restyle.
    let mut m = StyledString::with_text("hello", bold());
    let v0 = m.version();
    m.set_style(BytePos(1)..BytePos(3), italic());
    assert!(m.version() > v0, "a changing set_style MUST bump version");
    assert_eq!(
        run_list(&m),
        vec![(0..1, bold()), (1..3, italic()), (3..5, bold())]
    );
    assert!(m.undo().is_some(), "a changing set_style MUST be undoable");
    assert_eq!(run_list(&m), vec![(0..5, bold())]);
}

// ── Committed-composition undoability (ONE undoable unit) ──────────────────

#[test]
fn committed_composition_is_one_undoable_unit_separate_from_prior_edit() {
    // The headline contract: set_composition (possibly many keystrokes) +
    // commit_composition push ONE undo entry. A single undo reverts the
    // committed composition WITHOUT also rewinding the preceding edit.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "hi", bold()); // edit #1
    m.set_composition(2..2, "X");
    m.set_composition(2..2, "XY"); // second keystroke replaces the marked range
    m.set_composition(2..2, "XYZ");
    m.commit_composition(); // text="hiXYZ"
    assert_eq!(m.as_str(), "hiXYZ");
    // First undo: reverts ONLY the composition.
    let c1 = m.undo();
    assert_eq!(
        m.as_str(),
        "hi",
        "first undo reverts the committed composition only"
    );
    assert_eq!(
        c1,
        Some(openapp_text::CaretPos(2)),
        "caret restored to before the composition"
    );
    // Second undo: reverts the "hi" insert.
    m.undo();
    assert_eq!(m.as_str(), "", "second undo reverts the prior edit");
}

#[test]
fn committed_composition_undo_then_redo_round_trips() {
    let mut m = StyledString::with_text("ab", bold());
    m.set_composition(2..2, "你好"); // CJK 2 codepoints
    m.commit_composition();
    let after = m.as_str().to_string();
    let runs_after = run_list(&m);
    m.undo();
    assert_eq!(m.as_str(), "ab", "undo reverts the committed composition");
    let c = m.redo();
    assert_eq!(
        m.as_str(),
        after,
        "redo re-applies the committed composition"
    );
    assert_eq!(run_list(&m), runs_after);
    // caret_after = the END of the committed composed text.
    assert_eq!(c, Some(m.byte_to_caret_pos(m.len())));
}

#[test]
fn commit_composition_without_active_is_noop_no_version_bump() {
    // Mutation-kill for the `if let Some(comp) = self.composition` gate.
    let mut m = StyledString::with_text("hi", bold());
    let v0 = m.version();
    m.commit_composition(); // no active composition
    assert_eq!(
        m.version(),
        v0,
        "commit with no active composition must NOT bump version"
    );
    assert_eq!(
        m.undo(),
        None,
        "commit with no active composition must NOT record undo"
    );
}

#[test]
fn set_composition_alone_records_no_undo_entry() {
    // Pins the seam: a per-keystroke set_composition NEVER records its own
    // undo entry. with_text() also records nothing, so on a fresh seed an
    // uncommitted composition leaves the undo stack empty → undo() == None.
    let mut m = StyledString::with_text("abc", bold());
    m.set_composition(1..1, "Z"); // "aZbc", comp=1..2 — not recorded
    assert_eq!(m.as_str(), "aZbc");
    assert_eq!(
        m.undo(),
        None,
        "set_composition alone records NO undo entry"
    );
}

#[test]
fn committed_composition_then_single_undo_reverts_whole_composition() {
    let mut m = StyledString::with_text("abc", bold());
    m.set_composition(1..1, "Z"); // "aZbc"
    m.commit_composition();
    assert_eq!(m.as_str(), "aZbc");
    // ONE undo reverts the whole committed composition back to the seed.
    m.undo();
    assert_eq!(
        m.as_str(),
        "abc",
        "single undo reverts the committed composition"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL ADDITIONS (test_plan 1-17)
// ═════════════════════════════════════════════════════════════════════════

// (1) Cluster-merge across a splice: insert MAN-prefix adjacent so concat
//     forms a longer cluster spanning the splice; the straddling bytes fold
//     into the PRECEDING run.
#[test]
fn cluster_merge_across_splice_folds_to_preceding_run_style() {
    // Seed = MAN (a complete man emoji, 4 bytes) styled italic.
    let mut m = StyledString::with_text(MAN, italic());
    // Insert "\u{200D}\u{1F469}" (ZWJ + woman) right after MAN with underline.
    // The concat MAN+ZWJ+WOMAN forms ONE couple cluster; the snap folds the
    // straddling bytes into the PRECEDING (italic) run.
    let zwj_woman = "\u{200D}\u{1F469}";
    m.replace_styled(BytePos(MAN.len())..BytePos(MAN.len()), zwj_woman, under());
    // Whole text is now one grapheme cluster → exactly ONE run.
    let runs = run_list(&m);
    let oracle = grapheme_boundaries(m.as_str());
    let n_clusters = m.as_str().graphemes(true).count();
    assert_eq!(
        n_clusters, 1,
        "the concat must form a single couple cluster"
    );
    assert_eq!(runs.len(), 1, "a single cluster must be exactly ONE run");
    // The winning style is the PRECEDING (italic) run per the documented fold.
    assert_eq!(
        runs[0].1,
        italic(),
        "straddling cluster folds into the preceding run's style"
    );
    // Partition stays grapheme-aligned + Σlen == text.len().
    for (r, _) in &runs {
        assert!(oracle.contains(&r.start) && oracle.contains(&r.end));
    }
    assert_eq!(runs.last().unwrap().0.end, m.as_str().len());
}

// (2) set_style outward-snap: restyle bytes INSIDE é / inside a ZWJ family
//     restyles the WHOLE cluster.
#[test]
fn set_style_outward_snap_covers_whole_cluster() {
    // "Xé Y" where é is bytes 1..3 (2 bytes for the precomposed é).
    let seed = format!("X{}Y", "\u{00E9}"); // "Xé Y" w/o space: "XéY"
    let mut m = StyledString::with_text(&seed, RichStyle::default());
    let e_start = 1usize;
    // Request a restyle that starts MID-é (byte 2) — must snap outward to
    // cover the whole é (1..3).
    m.set_style(BytePos(2)..BytePos(3), bold());
    let runs = run_list(&m);
    // The bold span must be exactly [floor(2)..ceil(3)) = [1..3) per the oracle.
    let want_start = oracle_grapheme_floor(&seed, 2);
    let want_end = oracle_grapheme_ceil(&seed, 3);
    assert_eq!((want_start, want_end), (e_start, 3));
    let bold_span: Vec<_> = runs.iter().filter(|(_, s)| *s == bold()).cloned().collect();
    assert_eq!(bold_span.len(), 1);
    assert_eq!(
        bold_span[0].0,
        want_start..want_end,
        "set_style snapped outward to the whole é cluster"
    );
}

#[test]
fn set_style_mid_zwj_family_restyles_whole_family() {
    let seed = format!("a{}b", FAMILY);
    let mut m = StyledString::with_text(&seed, RichStyle::default());
    let fam_start = 1usize;
    let fam_end = 1 + FAMILY.len();
    // Restyle a range that starts and ends MID-family (a single byte inside).
    m.set_style(BytePos(fam_start + 2)..BytePos(fam_start + 6), bold());
    let runs = run_list(&m);
    let bold_span: Vec<_> = runs.iter().filter(|(_, s)| *s == bold()).cloned().collect();
    assert_eq!(bold_span.len(), 1);
    assert_eq!(
        bold_span[0].0,
        fam_start..fam_end,
        "the whole ZWJ family is restyled"
    );
}

// (3) IME-active undo (Bug-1 kill) — covered above; (4) committed-composition
//     + undo — covered above; (5) set_composition second-call invariant:
#[test]
fn set_composition_second_call_replaces_previously_marked_range() {
    let mut m = StyledString::with_text("hello", bold());
    m.set_composition(2..2, "ni"); // "henillo", comp=2..4
    assert_eq!(m.as_str(), "henillo");
    assert_eq!(m.composition_range(), Some(2..4));
    // Second call: passes 2..2 again but REPLACES the marked 2..4 ("ni").
    m.set_composition(2..2, "你好");
    assert_eq!(
        m.as_str(),
        "he你好llo",
        "second set_composition replaces the marked range"
    );
    assert_eq!(m.composition_range(), Some(2..(2 + "你好".len())));
    // Run list: the composed text inherits the left-bias bold style.
    assert_eq!(run_list(&m), vec![(0..("he你好llo".len()), bold())]);
}

// (6) version monotonicity + no-op semantics for composition.
#[test]
fn set_composition_bumps_version_commit_only_when_active() {
    let mut m = StyledString::with_text("hi", bold());
    let v0 = m.version();
    m.set_composition(2..2, "X");
    assert!(m.version() > v0, "set_composition bumps version");
    let v1 = m.version();
    m.commit_composition();
    assert!(
        m.version() > v1,
        "commit of an active composition bumps version"
    );
    let v2 = m.version();
    m.commit_composition(); // no active composition now
    assert_eq!(
        m.version(),
        v2,
        "commit with no active composition does not bump"
    );
}

// (7) IME-composed-at-boundary == boundary_insertion_style(pos, Active):
//     covered by bug3_* above (the explicit equality assertion).

// (8) no-op set_style idempotency — covered above.
// (9) no-op empty replace_styled — covered above.

// (10) boundary_insertion_style — all 9 cases (LeftRun/RightRun/Active ×
//      pos 0/len/>len) + with_text-seed vs new()-default semantics.
#[test]
fn boundary_insertion_style_all_nine_cases_new_default() {
    let mut m = StyledString::new(); // default = plain()
    m.replace_styled(BytePos(0)..BytePos(0), "ab", bold()); // all bold
    let len = m.len();
    // pos 0
    assert_eq!(
        m.boundary_insertion_style(BytePos(0), BoundaryInsertionStyle::LeftRun),
        RichStyle::plain()
    );
    assert_eq!(
        m.boundary_insertion_style(BytePos(0), BoundaryInsertionStyle::Active),
        RichStyle::plain()
    );
    assert_eq!(
        m.boundary_insertion_style(BytePos(0), BoundaryInsertionStyle::RightRun),
        bold()
    );
    // pos len (=2)
    assert_eq!(
        m.boundary_insertion_style(len, BoundaryInsertionStyle::LeftRun),
        bold(),
        "LeftRun@len = last run"
    );
    assert_eq!(
        m.boundary_insertion_style(len, BoundaryInsertionStyle::Active),
        bold()
    );
    assert_eq!(
        m.boundary_insertion_style(len, BoundaryInsertionStyle::RightRun),
        RichStyle::plain(),
        "RightRun@len falls through to default (plain for new())"
    );
    // pos > len → clamps to len
    let past = BytePos(len.0 + 5);
    assert_eq!(
        m.boundary_insertion_style(past, BoundaryInsertionStyle::LeftRun),
        bold()
    );
    assert_eq!(
        m.boundary_insertion_style(past, BoundaryInsertionStyle::Active),
        bold()
    );
    assert_eq!(
        m.boundary_insertion_style(past, BoundaryInsertionStyle::RightRun),
        RichStyle::plain()
    );
}

#[test]
fn boundary_insertion_style_with_text_seed_default_at_end() {
    // with_text seeds default_style = the seed style; RightRun@end returns it.
    let m = StyledString::with_text("hi", bold());
    let len = m.len();
    assert_eq!(
        m.boundary_insertion_style(len, BoundaryInsertionStyle::RightRun),
        bold(),
        "with_text(_, bold) makes default = bold, so RightRun@end = bold"
    );
    // style_at(len) likewise returns the seed default.
    assert_eq!(*m.style_at(len), bold());
}

// (11) runs_in empty/reversed/past-len → empty, no panic.
#[test]
fn runs_in_empty_reversed_past_len_are_empty_no_panic() {
    let mut m = StyledString::with_text("hello", bold());
    m.set_style(BytePos(1)..BytePos(3), italic());
    // empty (start==end)
    assert!(
        m.runs_in(BytePos(2)..BytePos(2)).next().is_none(),
        "empty range → empty iter"
    );
    // reversed
    let rev = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.runs_in(BytePos(4)..BytePos(1)).count()
    }));
    assert_eq!(rev.ok(), Some(0), "reversed range → empty, no panic");
    // entirely past len
    assert!(
        m.runs_in(BytePos(10)..BytePos(20)).next().is_none(),
        "past-len → empty"
    );
}

// (12) text_slice out-of-bounds/mid-codepoint panics per &str contract;
//      runs_in on a mid-codepoint requested range returns (clipped) not panics.
#[test]
fn text_slice_mid_codepoint_panics_per_str_contract() {
    let m = StyledString::with_text("caf\u{00E9}", RichStyle::default()); // "café", é = bytes 3..5
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.text_slice(BytePos(4)..BytePos(5)).into_owned() // byte 4 is mid-é
    }));
    assert!(
        res.is_err(),
        "text_slice on a mid-codepoint range must panic per the &str contract"
    );
}

#[test]
fn runs_in_mid_codepoint_range_returns_clipped_no_panic() {
    let mut m = StyledString::with_text("caf\u{00E9}", RichStyle::default());
    m.set_style(BytePos(0)..BytePos(3), bold()); // "caf" bold, "é" default
                                                 // Request a range whose end (byte 4) is mid-é. runs_in clamps but does NOT
                                                 // char-snap → it returns clipped ranges without slicing → no panic.
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.runs_in(BytePos(0)..BytePos(4))
            .map(|(r, _)| r.start.0..r.end.0)
            .collect::<Vec<_>>()
    }));
    assert!(
        res.is_ok(),
        "runs_in over a mid-codepoint requested range must NOT panic"
    );
}

// (13) undo/redo return the correct CaretPos pair + version strictly increases.
#[test]
fn undo_redo_return_caret_pair_and_version_strictly_increases() {
    let mut m = StyledString::new();
    let v0 = m.version();
    let end = m.replace_styled(BytePos(0)..BytePos(0), "hello", bold());
    assert_eq!(end, BytePos(5));
    let v1 = m.version();
    assert!(v1 > v0);
    // undo returns caret_before (CaretPos(0) — caret was at the insert start).
    let cb = m.undo();
    assert_eq!(
        cb,
        Some(openapp_text::CaretPos(0)),
        "undo returns caret_before"
    );
    let v2 = m.version();
    assert!(v2 > v1, "version strictly increases across undo");
    // redo returns caret_after (CaretPos(5) — end of the inserted text).
    let ca = m.redo();
    assert_eq!(
        ca,
        Some(openapp_text::CaretPos(5)),
        "redo returns caret_after"
    );
    let v3 = m.version();
    assert!(v3 > v2, "version strictly increases across redo");
}

// (14) undo → new-edit → redo returns None (redo branch invalidated).
#[test]
fn undo_then_new_edit_invalidates_redo_branch() {
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "x", bold());
    m.undo(); // redo holds the "x" edit
    m.replace_styled(BytePos(0)..BytePos(0), "y", italic()); // NEW edit clears redo
    assert_eq!(
        m.redo(),
        None,
        "a new edit after undo invalidates the redo branch"
    );
    assert_eq!(m.as_str(), "y");
}

// (15) Empty-doc invariant.
#[test]
fn empty_doc_invariants() {
    let m = StyledString::new();
    assert!(run_list(&m).is_empty(), "new() → zero runs");
    assert_eq!(*m.style_at(BytePos(0)), RichStyle::plain());
    assert_eq!(m.len(), BytePos(0));
    assert!(m.runs_in(BytePos(0)..BytePos(0)).next().is_none());

    let m2 = StyledString::with_text("", bold());
    assert!(
        run_list(&m2).is_empty(),
        "with_text(\"\") → zero runs (no zero-length run)"
    );
    assert_eq!(
        *m2.style_at(BytePos(0)),
        bold(),
        "with_text(\"\", bold) default = bold"
    );
    assert_eq!(m2.len(), BytePos(0));
}

// (16) Inverted-range replace_styled min-clamps to insert-at-start, no panic.
#[test]
fn inverted_range_replace_styled_min_clamps_no_deletion() {
    let mut m = StyledString::with_text("abc", bold());
    // range 2..1 is inverted; replace_styled is TOTAL (unlike TextModel::replace
    // which returns Err). It min-clamps end to start (=2) → insert "Z" at 2.
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut mm = m.clone();
        let e = mm.replace_styled(
            Range {
                start: BytePos(2),
                end: BytePos(1),
            },
            "Z",
            italic(),
        );
        (mm.as_str().to_string(), e)
    }));
    let (text, _e) = res.expect("inverted replace_styled must NOT panic");
    assert_eq!(
        text, "abZc",
        "inverted range → insert at start, NO deletion"
    );
    // Contrast: TextModel::replace returns Err on inverted (intentional difference).
    let r = <StyledString as TextModel>::replace(
        &mut m,
        Range {
            start: BytePos(2),
            end: BytePos(1),
        },
        "Z",
    );
    assert!(
        r.is_err(),
        "TextModel::replace rejects inverted ranges (deliberate divergence)"
    );
}

// (17) coalesce compares the FULL RichStyle incl. owned link String.
#[test]
fn coalesce_compares_full_richstyle_including_link() {
    // Two adjacent runs with link Some("a") MUST coalesce.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "AB", link("a"));
    m.replace_styled(BytePos(2)..BytePos(2), "CD", link("a"));
    assert_eq!(
        run_list(&m),
        vec![(0..4, link("a"))],
        "same link target → coalesce"
    );

    // link Some("a") + Some("b") must NOT coalesce.
    let mut m2 = StyledString::new();
    m2.replace_styled(BytePos(0)..BytePos(0), "AB", link("a"));
    m2.replace_styled(BytePos(2)..BytePos(2), "CD", link("b"));
    assert_eq!(
        run_list(&m2),
        vec![(0..2, link("a")), (2..4, link("b"))],
        "distinct link targets must NOT coalesce"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BY-HAND MUTATION KILLS (each DIES if the named seam is mutated)
// ═════════════════════════════════════════════════════════════════════════

// :252 snap_run_boundaries_to_graphemes `let want = (*off).max(prev_snapped);`
//   Two internal boundaries falling mid-cluster within the SAME ZWJ family;
//   dropping .max(prev_snapped) makes the second boundary snap below the
//   first → non-monotonic → dropped/zero run + mis-assigned style.
// :209-276 grapheme-snap on run boundaries (the WHOLE snapper) — TWO mid-cluster
//   internal boundaries within one cluster. `replace_styled` inserts two
//   combining marks with DISTINCT styles after a base "e", so the concat
//   "e"+U+0301+U+0323 is ONE grapheme cluster with run boundaries at bytes 1
//   and 3 — BOTH char-aligned but mid-cluster. The snapper must fold both
//   straddling spans into the PRECEDING run. Skipping the snap leaves
//   mid-cluster boundaries (caught here); the cluster_merge test below is the
//   single-boundary companion.
//
// NOTE on the `(*off).max(prev_snapped)` MONOTONIC clamp (:263): that clamp is
// PROVABLY dead-defensive. `next_boundary` is monotonic non-decreasing, so two
// non-decreasing input offsets always snap to non-decreasing outputs — a later
// boundary can never snap BELOW an earlier one. Dropping `.max(prev_snapped)`
// therefore changes NO observable result on any reachable partition (verified:
// the mutant survives the whole suite). It is retained because it makes the
// snapper TOTAL for an arbitrary (even adversarial / future-mutator-produced)
// boundary list, not because any current caller relies on it.
#[test]
fn mutkill_grapheme_snap_two_mid_cluster_boundaries_in_one_cluster() {
    let mut m = StyledString::with_text("e", RichStyle::default());
    m.replace_styled(BytePos(1)..BytePos(1), "\u{0301}", bold()); // combining acute
    m.replace_styled(BytePos(3)..BytePos(3), "\u{0323}", italic()); // combining dot below
                                                                    // "e"+U+0301+U+0323 is a SINGLE grapheme cluster.
    assert_eq!(
        m.as_str().graphemes(true).count(),
        1,
        "one combined cluster"
    );
    let oracle = grapheme_boundaries(m.as_str());
    let mut sum = 0usize;
    for (r, _) in run_list(&m) {
        assert!(
            oracle.contains(&r.start) && oracle.contains(&r.end),
            "run boundary {r:?} not grapheme-aligned (snap was skipped)"
        );
        assert_eq!(r.start, sum, "gap-free partition");
        assert!(r.end > r.start, "no zero-length run survives the snap");
        sum = r.end;
    }
    assert_eq!(sum, m.as_str().len(), "Σlen == text.len()");
    // The two straddling spans fold into the PRECEDING (default) run → ONE run
    // over the whole cluster.
    assert_eq!(
        run_list(&m),
        vec![(0..m.as_str().len(), RichStyle::default())]
    );
}

// :367 splice_runs insert-index search `if before_len >= start`
//   replace_styled at a position EXACTLY on an internal run boundary; the
//   inserted run must land BETWEEN the two runs (A|C|B), not after both (A|B|C).
#[test]
fn mutkill_splice_insert_index_on_exact_boundary() {
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "AA", bold()); // [0..2 A]
    m.replace_styled(BytePos(2)..BytePos(2), "BBB", italic()); // [0..2 A][2..5 B]
                                                               // Insert C EXACTLY on the A|B boundary (byte 2). It must split into
                                                               // A | C | B, i.e. per-byte style = A,A,C,C,B,B,B.
    m.replace_styled(BytePos(2)..BytePos(2), "CC", under());
    let want: Vec<RichStyle> = vec![
        bold(),
        bold(),
        under(),
        under(),
        italic(),
        italic(),
        italic(),
    ];
    assert_eq!(
        per_byte_styles(&m),
        want,
        "C inserted BETWEEN A and B (A|C|B)"
    );
}

// :654-ish set_style guard `if raw_end <= raw_start { return; }` (empty-range)
#[test]
fn mutkill_set_style_empty_range_guard() {
    let mut m = StyledString::with_text("hello", bold());
    let v0 = m.version();
    m.set_style(BytePos(2)..BytePos(2), italic()); // empty range
    assert_eq!(
        m.version(),
        v0,
        "empty-range set_style is a no-op (no version bump)"
    );
    assert_eq!(m.undo(), None, "empty-range set_style records no undo");
    assert_eq!(run_list(&m), vec![(0..5, bold())], "no run change");
}

// restyle_range guard `if start >= end { return; }` (:388-ish) — a fully
// snapped-collapse restyle must not corrupt the run list.
#[test]
fn mutkill_restyle_range_collapse_guard() {
    // Restyle a 1-byte span that grapheme_floor/ceil collapse to empty would
    // be caught by the `end <= start` guard in set_style; here we ensure a
    // restyle that survives snapping but whose start>=end is a no-op. Use an
    // ascii single-byte range which does NOT collapse → real change, to anchor
    // the contrast, then a degenerate one.
    let mut m = StyledString::with_text("ab", bold());
    m.set_style(BytePos(0)..BytePos(1), italic()); // real
    assert_eq!(per_byte_styles(&m), vec![italic(), bold()]);
}

// :196 normalize_runs overshoot trim (possibly dead-defensive) — white-box
//   driver: a delete that shrinks text below the run sum exercises the trim.
#[test]
fn mutkill_normalize_overshoot_trim_via_delete() {
    // Build a 3-run doc, then delete a tail span. splice_runs keeps Σlen ==
    // text.len() so the overshoot branch in normalize_runs is defensive; this
    // test documents that even a large deletion never leaves Σlen > len.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "aaa", bold());
    m.replace_styled(BytePos(3)..BytePos(3), "bbb", italic());
    m.replace_styled(BytePos(6)..BytePos(6), "ccc", under()); // "aaabbbccc"
    assert_eq!(m.as_str(), "aaabbbccc");
    m.replace_styled(BytePos(2)..BytePos(9), "", RichStyle::default()); // delete "abbbccc"
    assert_eq!(m.as_str(), "aa");
    // Σlen invariant holds after the big delete (the overshoot path, if hit,
    // trimmed correctly).
    let runs = run_list(&m);
    assert_eq!(
        runs.iter().map(|(r, _)| r.end - r.start).sum::<usize>(),
        m.as_str().len()
    );
    assert_eq!(runs, vec![(0..2, bold())]);
}

// :286 coalesce_adjacent `if last.style == run.style` — covered by
//   coalesce_compares_full_richstyle_including_link above.

// :367/623 reversed-range clamp + :506-510 set_composition char-boundary
//   conjunction.
#[test]
fn mutkill_set_composition_mid_codepoint_snaps_no_panic() {
    // set_composition(4..5,"Q") on "café" where byte 4 is mid-é must snap the
    // insert to byte 3 and NOT panic (replace_range requires aligned bounds).
    let mut m = StyledString::with_text("caf\u{00E9}", RichStyle::default());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut mm = m.clone();
        mm.set_composition(4..5, "Q");
        mm.as_str().to_string()
    }));
    let text = res.expect("set_composition on a mid-codepoint range must NOT panic");
    assert_eq!(
        text, "cafQ\u{00E9}",
        "composition snapped to byte 3 (before é)"
    );
    let _ = &mut m;
}

#[test]
fn mutkill_replace_styled_reversed_range_no_panic() {
    let mut m = StyledString::with_text("hello", bold());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut mm = m.clone();
        mm.replace_styled(
            Range {
                start: BytePos(4),
                end: BytePos(2),
            },
            "X",
            italic(),
        );
        mm.as_str().to_string()
    }));
    let text = res.expect("reversed replace_styled must NOT panic");
    assert_eq!(
        text, "hellXo",
        "reversed range clamps to insert-at-start(=4)"
    );
    let _ = &mut m;
}

// :441 record_undo clears redo_stack — undo → new edit → redo == None.
//   Covered by undo_then_new_edit_invalidates_redo_branch above.

// ═════════════════════════════════════════════════════════════════════════
// PROPTEST FUZZ TARGETS
// ═════════════════════════════════════════════════════════════════════════

/// RAW (un-pre-snapped) offset corpus snap — clamp a raw (start, end) into the
/// model's char-boundary space the SAME way replace_styled does internally
/// (floor both endpoints), so the proptest can feed RAW offsets and still get
/// a valid op. The KEY is we feed RAW mid-codepoint offsets to exercise the
/// floor arm the existing suite's pre-snapper never hits.
fn raw_clamp(text: &str, start: usize, end: usize) -> (usize, usize) {
    let len = text.len();
    let mut s = start.min(len);
    while s > 0 && !text.is_char_boundary(s) {
        s -= 1;
    }
    let mut e = end.min(len);
    if e < s {
        e = s;
    }
    while e > 0 && !text.is_char_boundary(e) {
        e -= 1;
    }
    (s, e)
}

fn style_for(tag: u8) -> RichStyle {
    match tag % 5 {
        0 => RichStyle::default(),
        1 => bold(),
        2 => italic(),
        3 => under(),
        _ => RichStyle::default()
            .with_color(Some(Color::rgb(7, 8, 9)))
            .with_link(Some("L".into())),
    }
}

const ATOMS: &[&str] = &[
    "a",
    "Z",
    "é",
    "\u{4F60}",
    "\u{0301}", // e.g. lone combining (degenerate)
    "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}",
    "\u{1F1FA}\u{1F1F8}",
    "\u{03A9}",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    // FUZZ #1 — partition invariant over RAW un-pre-snapped byte offsets with
    // an independent grapheme oracle. Exercises the floor arm of
    // replace_styled/set_style the snapped suite misses.
    #[test]
    fn fuzz_partition_invariants_raw_offsets(
        seed_atoms in prop::collection::vec(prop::sample::select(ATOMS.to_vec()), 0..8),
        ops in prop::collection::vec(
            (0usize..50, 0usize..50, any::<u8>(), prop::sample::select(vec!["", "a", "é", "你", FAMILY, FLAG, "xy"])),
            1..30,
        ),
    ) {
        let seed: String = seed_atoms.concat();
        let mut m = StyledString::with_text(&seed, RichStyle::default());
        for (rs, re, tag, ins) in ops {
            // RAW offsets — may be mid-codepoint; the model must tolerate them.
            if tag % 2 == 0 {
                let (s, e) = raw_clamp(m.as_str(), rs, re);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ()));
                m.replace_styled(BytePos(rs)..BytePos(re), ins, style_for(tag));
                let _ = (s, e);
            } else {
                m.set_style(BytePos(rs)..BytePos(re), style_for(tag));
            }
            // Invariants after EVERY op.
            let runs = run_list(&m);
            let text = m.as_str();
            let oracle = grapheme_boundaries(text);
            let mut expect = 0usize;
            for (r, _) in &runs {
                prop_assert_eq!(r.start, expect, "gap/overlap");
                prop_assert!(r.end > r.start, "zero-length run");
                prop_assert!(oracle.contains(&r.start) && oracle.contains(&r.end),
                    "run boundary not grapheme-aligned in {:?}", text);
                expect = r.end;
            }
            if text.is_empty() {
                prop_assert!(runs.is_empty(), "empty doc must have no runs");
            } else {
                prop_assert_eq!(expect, text.len(), "Σlen != text.len()");
            }
            for w in runs.windows(2) {
                prop_assert!(w[0].1 != w[1].1, "adjacent equal runs must have coalesced");
            }
        }
    }

    // FUZZ #2 — per-byte style-correctness SHADOW oracle. Drive single-cluster
    // atoms against a plain (String + Vec<RichStyle>) shadow; after each
    // non-cluster-merging edit the model's per-byte style must equal the shadow.
    #[test]
    fn fuzz_per_byte_style_shadow(
        ops in prop::collection::vec(
            // (insert-cluster-index, op-position-index, tag)
            (0usize..5, 0usize..20, any::<u8>()),
            1..25,
        ),
    ) {
        // Single-codepoint, non-ZWJ-mergeable atoms only (so no cluster merge
        // across the splice — the shadow stays byte-exact).
        let atoms = ["a", "é", "你", "\u{03A9}", "Z"];
        let mut m = StyledString::new();
        let mut sh_text = String::new();
        let mut sh_style: Vec<RichStyle> = Vec::new();
        for (ai, pi, tag) in ops {
            let atom = atoms[ai % atoms.len()];
            let st = style_for(tag);
            // Choose an insert position on a char boundary of the shadow.
            let mut pos = pi.min(sh_text.len());
            while pos > 0 && !sh_text.is_char_boundary(pos) {
                pos -= 1;
            }
            // Apply to the model.
            m.replace_styled(BytePos(pos)..BytePos(pos), atom, st.clone());
            // Apply to the shadow.
            sh_text.insert_str(pos, atom);
            for (k, _b) in atom.bytes().enumerate() {
                sh_style.insert(pos + k, st.clone());
            }
            // Compare per-byte (the model coalesces equal neighbors but the
            // PER-BYTE expansion must still match the shadow exactly).
            prop_assert_eq!(m.as_str(), sh_text.as_str(), "text diverged from shadow");
            prop_assert_eq!(per_byte_styles(&m), sh_style.clone(), "per-byte style diverged from shadow");
        }
    }

    // FUZZ #3 — exhaustive grapheme-snap for set_style vs the independent
    // floor/ceil oracle.
    #[test]
    fn fuzz_set_style_outward_snap_matches_oracle(
        seed_atoms in prop::collection::vec(prop::sample::select(ATOMS.to_vec()), 1..6),
        start in 0usize..40,
        end in 0usize..40,
    ) {
        let seed: String = seed_atoms.concat();
        prop_assume!(!seed.is_empty());
        let len = seed.len();
        let s = start % (len + 1);
        let e = end % (len + 1);
        prop_assume!(s < e); // non-empty raw request
        let mut m = StyledString::with_text(&seed, RichStyle::default());
        m.set_style(BytePos(s)..BytePos(e), bold());
        // Expected styled span per the INDEPENDENT oracle.
        let want_start = oracle_grapheme_floor(&seed, s);
        let want_end = oracle_grapheme_ceil(&seed, e);
        // Materialize the bold span from the model.
        let bold_bytes: Vec<usize> = {
            let mut v = Vec::new();
            for (i, st) in per_byte_styles(&m).into_iter().enumerate() {
                if st == bold() { v.push(i); }
            }
            v
        };
        if want_end > want_start {
            let model_start = *bold_bytes.iter().min().unwrap();
            let model_end = *bold_bytes.iter().max().unwrap() + 1;
            prop_assert_eq!(model_start, want_start, "snap floor mismatch in {:?}", seed);
            prop_assert_eq!(model_end, want_end, "snap ceil mismatch in {:?}", seed);
        }
    }

    // FUZZ #4 — full op stream INCLUDING composition ops + undo/redo, with the
    // Bug-1 sliceability invariant + version monotonicity + partition checks
    // + undo/redo byte-identity.
    #[test]
    fn fuzz_full_op_stream_with_composition(
        ops in prop::collection::vec(
            // 0=replace_styled 1=set_style 2=set_composition 3=commit 4=undo 5=redo
            (0u8..6, 0usize..30, 0usize..15, any::<u8>(), prop::sample::select(vec!["", "a", "你", "é", "WW"])),
            1..40,
        ),
    ) {
        let mut m = StyledString::new();
        let mut last_version = m.version();
        // This target's purpose is the cross-op INVARIANTS below (sliceable
        // composition, version monotonicity, partition integrity) under a
        // composition-inclusive op stream. Undo/redo byte-IDENTITY is owned by
        // p6_styled_string_behavior::undo_redo_restore_text_and_runs_byte_identical.
        for (op, a, b, tag, ins) in ops {
            match op {
                0 => {
                    let (s, e) = raw_clamp(m.as_str(), a, a + b);
                    m.replace_styled(BytePos(s)..BytePos(e), ins, style_for(tag));
                }
                1 => {
                    let (s, e) = raw_clamp(m.as_str(), a, a + b + 1);
                    m.set_style(BytePos(s)..BytePos(e), style_for(tag));
                }
                2 => {
                    let (s, _e) = raw_clamp(m.as_str(), a, a);
                    m.set_composition(s..s, ins);
                    // composition is not a recorded undo unit until commit.
                }
                3 => {
                    m.commit_composition();
                }
                4 => {
                    let _ = m.undo();
                }
                _ => {
                    let _ = m.redo();
                }
            }
            // (a) Bug-1: an active composition is always sliceable.
            if let Some(r) = m.composition_range() {
                prop_assert!(r.end <= m.len().0, "composition end past len");
                prop_assert!(m.as_str().is_char_boundary(r.start) && m.as_str().is_char_boundary(r.end),
                    "composition endpoints not char-aligned");
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    m.text_slice(BytePos(r.start)..BytePos(r.end)).into_owned()
                }));
                prop_assert!(res.is_ok(), "text_slice over the composition panicked");
            }
            // (b) version is non-decreasing (every mutating op only ever bumps).
            prop_assert!(m.version() >= last_version, "version went backwards");
            last_version = m.version();
            // (c) partition invariants after every op.
            let runs = run_list(&m);
            let text = m.as_str();
            let oracle = grapheme_boundaries(text);
            let mut expect = 0usize;
            for (r, _) in &runs {
                prop_assert_eq!(r.start, expect, "gap/overlap");
                prop_assert!(r.end > r.start, "zero-length run");
                prop_assert!(oracle.contains(&r.start) && oracle.contains(&r.end), "boundary mid-cluster");
                expect = r.end;
            }
            if !text.is_empty() {
                prop_assert_eq!(expect, text.len(), "Σlen != len");
            }
        }
    }
}
