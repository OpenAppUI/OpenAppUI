//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ A4-08 / D4 — ONE undo policy across the three text engines.        ║
//! ║                                                                    ║
//! ║ Before this card the three text-tier history engines each shipped  ║
//! ║ a DIFFERENT policy:                                                 ║
//! ║   • EditHistory  — per-keystroke, UNBOUNDED, no coalescing.         ║
//! ║   • StyledString — full (text,runs,objects) snapshot per edit,      ║
//! ║                    UNBOUNDED — the ~100 KB × 10 k-keystroke ≈ 1 GB  ║
//! ║                    memory bomb.                                     ║
//! ║   • DocHistory   — snapshot clone, CAPPED 100, run-coalesced.       ║
//! ║                                                                    ║
//! ║ They now share ONE policy object (`undo_policy::UndoRunPolicy`):    ║
//! ║   • an ALWAYS-ON capacity cap (`DEFAULT_MAX_UNDO_STEPS = 100`) —    ║
//! ║     the memory-bomb fix; and                                        ║
//! ║   • typing-run coalescing with an explicit run-break rule           ║
//! ║     (`break_run`) — opt-in on EditHistory/StyledString, the         ║
//! ║     `SnapshotSource::Text` path on DocHistory.                      ║
//! ║                                                                    ║
//! ║ WITNESSES:                                                          ║
//! ║   1. StyledString bounded-`undo_depth` soak (RED pre-cap: the       ║
//! ║      snapshot stack grew one full clone PER keystroke).             ║
//! ║   2. Typing-run coalescing + break rule for EditHistory +           ║
//! ║      StyledString (a run of chars = ONE step; a pause / structural  ║
//! ║      edit / undo closes the run).                                   ║
//! ║   3. Parity: the three engines answer the SAME undo/redo script     ║
//! ║      identically at the model level (per-edit AND coalesced).       ║
//! ╚══════════════════════════════════════════════════════════════════╝

use openapp_text::caret::{BytePos, CaretPos};
use openapp_text::rich_doc::{DocCaret, RichDocModel};
use openapp_text::rich_style::RichStyle;
use openapp_text::styled_model::StyledTextModel;
use openapp_text::{
    DocHistory, EditHistory, SnapshotSource, StyledString, TextModel, UndoableTextModel,
};

/// The shared cap (mirrors `undo_policy::DEFAULT_MAX_UNDO_STEPS`, which is
/// crate-internal). All three engines drop the oldest step beyond this.
const CAP: usize = 100;

/// Workspace stress-divisor contract: a large loop divides its count by
/// `OPENAPP_STRESS_DIVISOR` (default 10; `--full` = 1), floor 1.
fn stress_divisor() -> usize {
    std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1)
        .max(1)
}

// ─────────────────────────────────────────────────────────────────────────
// (1) StyledString bounded-undo soak — the memory-bomb witness.
// ─────────────────────────────────────────────────────────────────────────

/// Seed a ~100 KB styled document, then hammer it with many single-grapheme
/// insertions (the historical memory bomb: each recorded a FULL
/// `(text, runs, objects)` snapshot into an UNBOUNDED `Vec`, so 10 k keystrokes
/// over 100 KB rich text retained ≈ 1 GB). The shared capacity cap bounds
/// `undo_depth()` regardless of session length.
///
/// **RED pre-fix:** without the cap, `undo_depth()` equals the number of
/// keystrokes (well past `CAP`), and the retained snapshot bytes grow linearly
/// with the session. **GREEN:** `undo_depth() <= CAP`.
#[test]
fn styled_string_undo_depth_is_bounded_under_a_keystroke_soak() {
    // ~100 KB seed (single plain run).
    let seed = "x".repeat(100_000);
    let mut m = StyledString::with_text(seed, RichStyle::plain());

    // Enough keystrokes to comfortably exceed the cap even at the default
    // stress divisor (10): 1_200 / 10 = 120 > 100.
    let keystrokes = (1_200 / stress_divisor()).max(150);
    for _ in 0..keystrokes {
        let end = m.len();
        // A single-grapheme insertion at the end — the coalescible typing
        // unit. Default coalescing is OFF, so each is its own step; the CAP
        // is what bounds the stack.
        let _ = <StyledString as TextModel>::replace(&mut m, end..end, "a");
    }

    assert!(
        m.undo_depth() <= CAP,
        "A4-08 memory bomb: after {keystrokes} keystrokes the StyledString undo \
         stack must be CAPPED at {CAP} full snapshots, got undo_depth={} \
         (pre-fix this grew ONE ~100 KB clone per keystroke, unbounded)",
        m.undo_depth()
    );
    // The cap is actually reached (the soak drove far more than CAP edits),
    // so the bound is load-bearing, not vacuous.
    assert_eq!(
        m.undo_depth(),
        CAP,
        "the soak drove > {CAP} edits, so the capped stack sits exactly at {CAP}"
    );
}

/// Round-trip identity within the capped window: undo `K` steps then redo the
/// same `K` restores the document byte-identical (text + run styles). Uses a
/// short scripted run that stays inside the cap.
#[test]
fn styled_string_capped_window_undo_then_redo_is_identity() {
    let mut m = StyledString::with_text("seed", RichStyle::plain());
    // 40 single-char edits (< CAP, so none are dropped).
    for i in 0..40u8 {
        let end = m.len();
        let ch = ((b'a' + (i % 26)) as char).to_string();
        let _ = <StyledString as TextModel>::replace(&mut m, end..end, &ch);
    }
    let final_text = m.as_str().to_string();
    let final_style = m.style_at(BytePos(0)).clone();
    let depth = m.undo_depth();
    assert_eq!(depth, 40, "40 edits under the cap → 40 steps");

    // Undo the whole window, then redo it.
    for _ in 0..depth {
        assert!(m.undo().is_some(), "undo within the recorded window");
    }
    for _ in 0..depth {
        assert!(m.redo().is_some(), "redo the whole window");
    }
    assert_eq!(
        m.as_str(),
        final_text,
        "round-trip restores the text identically"
    );
    assert_eq!(
        m.style_at(BytePos(0)),
        &final_style,
        "round-trip restores the run styles identically"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Typing-run coalescing + explicit run-break rule.
// ─────────────────────────────────────────────────────────────────────────

/// EditHistory: with coalescing ON, a run of single-grapheme insertions is ONE
/// undo step; `break_run` (a caret move / click) closes the run so the next
/// character opens a fresh step; ONE undo removes a whole run.
#[test]
fn edit_history_typing_run_coalesces_and_break_run_splits() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::new());
    h.set_coalesce_typing(true);

    // Type "abc" as three consecutive single-grapheme inserts.
    h.replace(BytePos(0)..BytePos(0), "a").unwrap();
    h.replace(BytePos(1)..BytePos(1), "b").unwrap();
    h.replace(BytePos(2)..BytePos(2), "c").unwrap();
    assert_eq!(h.inner(), "abc");
    assert_eq!(
        h.undo_depth(),
        1,
        "a coalesced typing run is ONE undo step (got {})",
        h.undo_depth()
    );

    // One undo removes the WHOLE run.
    assert!(h.undo().is_some());
    assert_eq!(h.inner(), "", "one undo removes the whole 'abc' run");

    // Redo re-applies the whole run atomically.
    assert!(h.redo().is_some());
    assert_eq!(h.inner(), "abc");
    assert_eq!(h.undo_depth(), 1);

    // A break_run (caret move) starts a fresh step: "abc" | "de" → 2 steps.
    h.break_run();
    h.replace(BytePos(3)..BytePos(3), "d").unwrap();
    h.replace(BytePos(4)..BytePos(4), "e").unwrap();
    assert_eq!(h.inner(), "abcde");
    assert_eq!(h.undo_depth(), 2, "break_run split the two runs");
    assert!(h.undo().is_some());
    assert_eq!(h.inner(), "abc", "first undo removes only the second run");
}

/// EditHistory: a STRUCTURAL edit (a delete — non-empty replaced range) closes
/// the typing run even without an explicit `break_run`.
#[test]
fn edit_history_structural_edit_closes_the_run() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    h.set_coalesce_typing(true);
    // Type a run at the end.
    h.replace(BytePos(3)..BytePos(3), "d").unwrap();
    h.replace(BytePos(4)..BytePos(4), "e").unwrap(); // one run so far
    assert_eq!(h.undo_depth(), 1);
    // A delete (structural — non-empty old range) opens a new step and ends
    // the run.
    h.replace(BytePos(0)..BytePos(1), "").unwrap(); // delete 'a'
    assert_eq!(h.inner(), "bcde");
    assert_eq!(h.undo_depth(), 2, "structural delete opened a new step");
    // Typing after a structural edit opens a FRESH run, not a coalesce.
    h.replace(BytePos(4)..BytePos(4), "f").unwrap();
    assert_eq!(
        h.undo_depth(),
        3,
        "post-structural typing opens a fresh step"
    );
}

/// EditHistory: coalescing is OPT-IN. With it OFF (the default), each `replace`
/// is its own step — the seam-gate contract (`undo_depth()==3` after three
/// typed chars) is preserved.
#[test]
fn edit_history_default_is_per_edit_no_coalescing() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::new());
    h.replace(BytePos(0)..BytePos(0), "a").unwrap();
    h.replace(BytePos(1)..BytePos(1), "b").unwrap();
    h.replace(BytePos(2)..BytePos(2), "c").unwrap();
    assert_eq!(
        h.undo_depth(),
        3,
        "default (coalescing OFF) records three per-keystroke steps"
    );
}

/// StyledString: with coalescing ON, a run of single-grapheme insertions is
/// ONE undo step; `break_run` splits; a `set_style` (structural) closes the run.
#[test]
fn styled_string_typing_run_coalesces_and_structural_edit_splits() {
    let mut m = StyledString::new();
    m.set_coalesce_typing(true);

    m.replace_styled(BytePos(0)..BytePos(0), "a", RichStyle::plain());
    m.replace_styled(BytePos(1)..BytePos(1), "b", RichStyle::plain());
    m.replace_styled(BytePos(2)..BytePos(2), "c", RichStyle::plain());
    assert_eq!(m.as_str(), "abc");
    assert_eq!(m.undo_depth(), 1, "coalesced typing run is ONE step");

    // break_run splits.
    m.break_run();
    m.replace_styled(BytePos(3)..BytePos(3), "d", RichStyle::plain());
    assert_eq!(m.undo_depth(), 2, "break_run started a fresh step");

    // A structural set_style closes the run: next typing opens a new step.
    let bold = RichStyle::plain().with_bold(true);
    m.set_style(BytePos(0)..BytePos(4), bold);
    assert_eq!(m.undo_depth(), 3, "set_style opened a structural step");
    m.replace_styled(BytePos(4)..BytePos(4), "e", RichStyle::plain());
    assert_eq!(
        m.undo_depth(),
        4,
        "typing after a structural edit opens a fresh step"
    );

    // One undo of the coalesced first run removes 'abc' in a single step once
    // we peel back to it.
    m.undo(); // remove 'e'
    m.undo(); // remove the set_style
    m.undo(); // remove 'd'
    assert_eq!(m.as_str(), "abc", "peeled back to the coalesced run");
    m.undo(); // remove the whole 'abc' run at once
    assert_eq!(m.as_str(), "", "one undo removes the whole coalesced run");
}

/// StyledString: coalescing is OPT-IN — default records one step per styled
/// edit (the per-edit snapshot-undo contract existing rich-text widgets rely on).
#[test]
fn styled_string_default_is_per_edit_no_coalescing() {
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "a", RichStyle::plain());
    m.replace_styled(BytePos(1)..BytePos(1), "b", RichStyle::plain());
    m.replace_styled(BytePos(2)..BytePos(2), "c", RichStyle::plain());
    assert_eq!(
        m.undo_depth(),
        3,
        "default (coalescing OFF) records three per-edit steps"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (3) Cross-engine parity — the same undo/redo script answered identically.
// ─────────────────────────────────────────────────────────────────────────

/// Drive the SAME logical script — insert a,b,c ; undo ; undo ; redo — against
/// all three engines with coalescing OFF (per-edit) and assert they agree on
/// the resulting plain text and undo/redo availability at every step.
#[test]
fn three_engines_agree_per_edit() {
    // EditHistory<openapp_text::GapBuffer>.
    let mut eh = EditHistory::new(openapp_text::GapBuffer::new());
    // StyledString.
    let mut ss = StyledString::new();
    // DocHistory over a RichDocModel (one empty paragraph).
    let mut dm = RichDocModel::new();
    dm.push_paragraph("", RichStyle::plain());
    let mut dh = DocHistory::new();
    let mut dcaret = DocCaret {
        block: 0,
        pos: BytePos(0),
    };

    // ── insert "a","b","c" as three per-edit steps ──
    for (i, ch) in ["a", "b", "c"].iter().enumerate() {
        let at = BytePos(i);
        eh.replace(at..at, ch).unwrap();
        ss.replace_styled(at..at, ch, RichStyle::plain());
        // DocHistory: snapshot the pre-edit state as a STRUCTURAL step (the
        // per-edit key), then mutate.
        dh.snapshot(&dm, dcaret, SnapshotSource::Structural);
        dcaret = dm.insert_text(dcaret, ch);
    }

    let text = |eh: &EditHistory<openapp_text::GapBuffer>| eh.inner().clone();
    assert_eq!(text(&eh), "abc");
    assert_eq!(ss.as_str(), "abc");
    assert_eq!(dm.full_text(), "abc");
    assert_eq!(eh.undo_depth(), 3);
    assert_eq!(ss.undo_depth(), 3);
    assert_eq!(dh.undo_len(), 3);

    // ── undo ──
    assert!(eh.undo().is_some());
    assert!(ss.undo().is_some());
    dcaret = dh.undo(&mut dm, dcaret).expect("doc undo");
    assert_eq!(text(&eh), "ab");
    assert_eq!(ss.as_str(), "ab");
    assert_eq!(dm.full_text(), "ab", "all three undo the 'c' identically");

    // ── undo ──
    assert!(eh.undo().is_some());
    assert!(ss.undo().is_some());
    dcaret = dh.undo(&mut dm, dcaret).expect("doc undo");
    assert_eq!(text(&eh), "a");
    assert_eq!(ss.as_str(), "a");
    assert_eq!(dm.full_text(), "a");

    // ── redo ──
    assert!(eh.redo().is_some());
    assert!(ss.redo().is_some());
    let _ = dh.redo(&mut dm, dcaret).expect("doc redo");
    assert_eq!(text(&eh), "ab");
    assert_eq!(ss.as_str(), "ab");
    assert_eq!(dm.full_text(), "ab", "all three redo the 'b' identically");
}

/// Parity of the COALESCED policy: a typing run of a,b,c collapses to ONE undo
/// step on all three engines, and a single undo empties the run.
#[test]
fn three_engines_agree_when_typing_run_coalesces() {
    // EditHistory + StyledString opt into coalescing.
    let mut eh = EditHistory::new(openapp_text::GapBuffer::new());
    eh.set_coalesce_typing(true);
    let mut ss = StyledString::new();
    ss.set_coalesce_typing(true);

    // DocHistory coalesces the same run via the `Text` snapshot source.
    let mut dm = RichDocModel::new();
    dm.push_paragraph("", RichStyle::plain());
    let mut dh = DocHistory::new();
    let mut dcaret = DocCaret {
        block: 0,
        pos: BytePos(0),
    };

    for (i, ch) in ["a", "b", "c"].iter().enumerate() {
        let at = BytePos(i);
        eh.replace(at..at, ch).unwrap();
        ss.replace_styled(at..at, ch, RichStyle::plain());
        dh.snapshot(&dm, dcaret, SnapshotSource::Text);
        dcaret = dm.insert_text(dcaret, ch);
    }

    assert_eq!(eh.inner(), "abc");
    assert_eq!(ss.as_str(), "abc");
    assert_eq!(dm.full_text(), "abc");
    // ONE undo step on every engine — the unified coalescing policy.
    assert_eq!(eh.undo_depth(), 1, "EditHistory: one coalesced step");
    assert_eq!(ss.undo_depth(), 1, "StyledString: one coalesced step");
    assert_eq!(dh.undo_len(), 1, "DocHistory: one coalesced step");

    // One undo empties the whole run on all three.
    assert!(eh.undo().is_some());
    assert!(ss.undo().is_some());
    let _ = dh.undo(&mut dm, dcaret).expect("doc undo");
    assert_eq!(eh.inner(), "", "EditHistory: one undo clears the run");
    assert_eq!(ss.as_str(), "", "StyledString: one undo clears the run");
    assert_eq!(dm.full_text(), "", "DocHistory: one undo clears the run");
}

// ─────────────────────────────────────────────────────────────────────────
// (4) Caret restored to where it was before the undone step (all engines
// carry the pre-step caret through the shared policy — the "caret restored"
// leg of the unified policy).
// ─────────────────────────────────────────────────────────────────────────

/// EditHistory: undo returns the caret recorded BEFORE the undone step
/// (`replace_with_caret`), and a coalesced run restores the run's START caret.
#[test]
fn edit_history_coalesced_run_restores_run_start_caret() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello "));
    h.set_coalesce_typing(true);
    // Caret is at byte 6 (== USV 6) before the run starts.
    let start_caret = CaretPos(6);
    let (_, _c1) = h
        .replace_with_caret(BytePos(6)..BytePos(6), "w", start_caret)
        .unwrap();
    let after_w = h.byte_to_caret_pos(BytePos(7));
    let (_, _c2) = h
        .replace_with_caret(BytePos(7)..BytePos(7), "o", after_w)
        .unwrap();
    assert_eq!(h.inner(), "hello wo");
    assert_eq!(h.undo_depth(), 1, "coalesced run");
    // Undo restores the caret to the run's START (before 'w' was typed).
    let restored = h.undo().expect("undo the run");
    assert_eq!(h.inner(), "hello ");
    assert_eq!(
        restored, start_caret,
        "undo restores the caret to where it was before the undone step"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (5) The capacity cap must NOT corrupt an open explicit transaction — a
// Findable replace-all over > CAP matches brackets one transaction that
// records > CAP intermediate snapshots and must still collapse to ONE step.
// (Regression guard: capping mid-transaction would invalidate `txn_floor`.)
// ─────────────────────────────────────────────────────────────────────────

/// StyledString: a transaction of far more than `CAP` styled edits collapses
/// to ONE undo step, and one undo reverts the whole transaction — the cap does
/// not drop the pre-transaction snapshot the collapse depends on.
#[test]
fn styled_string_over_cap_transaction_collapses_to_one_step() {
    let mut m = StyledString::with_text("base", RichStyle::plain());
    let before = m.as_str().to_string();
    m.begin_transaction();
    // 3 * CAP single-grapheme styled inserts inside ONE transaction.
    for i in 0..(3 * CAP) {
        let end = m.len();
        let ch = ((b'a' + (i % 26) as u8) as char).to_string();
        m.replace_styled(end..end, &ch, RichStyle::plain());
    }
    m.commit_transaction();
    assert_eq!(
        m.undo_depth(),
        1,
        "an over-cap transaction still collapses to ONE undo step (got {})",
        m.undo_depth()
    );
    assert!(m.undo().is_some());
    assert_eq!(
        m.as_str(),
        before,
        "one undo reverts the WHOLE transaction — the cap did not corrupt the \
         transaction floor"
    );
}

/// EditHistory: same guarantee for the delta engine (its transaction edits ride
/// `open_txn`, not the undo stack, so the cap never touches them mid-flight).
#[test]
fn edit_history_over_cap_transaction_collapses_to_one_step() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("base"));
    h.begin_transaction();
    for i in 0..(3 * CAP) {
        let end = h.len();
        let ch = ((b'a' + (i % 26) as u8) as char).to_string();
        h.replace(end..end, &ch).unwrap();
    }
    h.commit_transaction();
    assert_eq!(h.undo_depth(), 1, "over-cap transaction is ONE step");
    assert!(h.undo().is_some());
    assert_eq!(h.inner(), "base", "one undo reverts the whole transaction");
}

/// Explicit transactions stay independent of the typing runs on both sides.
#[test]
fn coalesced_typing_respects_nested_transaction_boundaries() {
    let mut plain = EditHistory::new(openapp_text::GapBuffer::new());
    plain.set_coalesce_typing(true);
    let mut styled = StyledString::new();
    styled.set_coalesce_typing(true);
    for model in [
        &mut plain as &mut dyn TextModel,
        &mut styled as &mut dyn TextModel,
    ] {
        model
            .replace_recording_caret(BytePos(0)..BytePos(0), "a", CaretPos(0))
            .unwrap();
        assert!(model.try_begin_transaction());
        model
            .replace_recording_caret(BytePos(1)..BytePos(1), "b", CaretPos(1))
            .unwrap();
        assert!(model.try_begin_transaction());
        model
            .replace_recording_caret(BytePos(2)..BytePos(2), "cd", CaretPos(2))
            .unwrap();
        model.try_commit_transaction();
        model
            .replace_recording_caret(BytePos(4)..BytePos(4), "e", CaretPos(4))
            .unwrap();
        model.try_commit_transaction();
        model
            .replace_recording_caret(BytePos(5)..BytePos(5), "f", CaretPos(5))
            .unwrap();
        assert_eq!(model.try_undo(), Some(CaretPos(5)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "abcde");
        assert_eq!(model.try_undo(), Some(CaretPos(1)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "a");
        assert_eq!(model.try_undo(), Some(CaretPos(0)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "");
        assert_eq!(model.try_redo(), Some(CaretPos(1)));
        assert_eq!(model.try_redo(), Some(CaretPos(5)));
        assert_eq!(model.try_redo(), Some(CaretPos(6)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "abcdef");
    }
}

#[test]
fn coalesced_typing_newline_is_a_structural_boundary() {
    for newline in ["\n", "\r", "\r\n"] {
        let mut plain = EditHistory::new(openapp_text::GapBuffer::new());
        plain.set_coalesce_typing(true);
        let mut styled = StyledString::new();
        styled.set_coalesce_typing(true);
        for model in [
            &mut plain as &mut dyn TextModel,
            &mut styled as &mut dyn TextModel,
        ] {
            model.replace(BytePos(0)..BytePos(0), "a").unwrap();
            model.replace(BytePos(1)..BytePos(1), newline).unwrap();
            let end = model.len();
            model.replace(end..end, "b").unwrap();
            model.try_undo();
            assert_eq!(
                model.text_slice(BytePos(0)..model.len()),
                format!("a{newline}")
            );
            model.try_undo();
            assert_eq!(model.text_slice(BytePos(0)..model.len()), "a");
            model.try_undo();
            assert_eq!(model.text_slice(BytePos(0)..model.len()), "");
        }
    }
}

#[test]
fn nonadjacent_typing_starts_a_new_run_for_every_model() {
    let mut plain = EditHistory::new(openapp_text::GapBuffer::from("abcd"));
    plain.set_coalesce_typing(true);
    let mut gap = EditHistory::new(openapp_text::GapBuffer::from("abcd"));
    gap.set_coalesce_typing(true);
    let mut styled = StyledString::with_text("abcd", RichStyle::plain());
    styled.set_coalesce_typing(true);
    for model in [
        &mut plain as &mut dyn TextModel,
        &mut gap as &mut dyn TextModel,
        &mut styled as &mut dyn TextModel,
    ] {
        model
            .replace_recording_caret(BytePos(4)..BytePos(4), "Z", CaretPos(4))
            .unwrap();
        // A caller may move its caret directly, without dispatching a key or
        // pointer event. Actual insertion adjacency still ends the old run.
        model
            .replace_recording_caret(BytePos(1)..BytePos(1), "Q", CaretPos(1))
            .unwrap();
        model
            .replace_recording_caret(BytePos(2)..BytePos(2), "R", CaretPos(2))
            .unwrap();
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "aQRbcdZ");
        assert_eq!(model.try_undo(), Some(CaretPos(1)));
        assert_eq!(
            model.text_slice(BytePos(0)..model.len()),
            "abcdZ",
            "only the adjacent QR run is undone"
        );
        assert_eq!(model.try_undo(), Some(CaretPos(4)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "abcd");
        assert_eq!(model.try_redo(), Some(CaretPos(5)));
        assert_eq!(model.try_redo(), Some(CaretPos(3)));
        assert_eq!(model.text_slice(BytePos(0)..model.len()), "aQRbcdZ");
    }
}
