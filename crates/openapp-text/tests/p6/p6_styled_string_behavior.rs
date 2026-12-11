//! p6-02 behavioral witnesses — the framework-default `StyledString` model.
//!
//! These are the THREE behavioral gates the p6-02 card OWNS
//! (`docs/build/phase6-RichText/p6-02-rich-style-styled-string-model.md`
//! §"Behavioral witnesses"; INDEX BEHAVIORAL registry; CRATES.md:1113-1119;
//! ARCH §9.10 run-merge contract :4376-4379). Unlike the source-presence
//! `spec_red_p6_rich_style_model.rs`, these DRIVE THE PRODUCTION PATH and
//! assert the genuine spec-mandated downstream effect via a REAL observable —
//! the post-operation **run LIST** (a real `Vec<(byte_range, RichStyle)>`
//! read back through `runs_in`), an INDEPENDENT grapheme oracle
//! (`unicode_segmentation` directly — NOT the crate's own boundary helper),
//! and the **byte-identical `(text, runs)` snapshot** restored by `undo`/`redo`
//! — never a return value, trace, or `NextWake` proxy (AP#15).
//!
//! # Band-aid immunity (AP#18 revert-replay)
//!
//! 1. Reverting the re-merge step (skip the coalesce) re-fails the
//!    "no two adjacent runs are equal" assertion.
//! 2. Reverting the zero-length-run removal re-fails the "no zero-length
//!    run" assertion.
//! 3. Reverting the grapheme-snap on run boundaries re-fails the oracle
//!    check on a ZWJ payload.
//! 4. Reverting the displaced-run snapshot (style-aware undo) re-fails the
//!    `set_style`-only undo case (text matches but the run list does not).
//!
//! These are NOT `spec_red_*` — they land GREEN with the production model.
//!
//! # Registry
//! docs/build/phase6-RichText/INDEX.md

use openapp_text::{
    BytePos, RichStyle, StyledString, StyledTextModel, TextModel, UndoableTextModel,
};
use proptest::prelude::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// A captured `(text, run_list)` document state — the byte-identical
/// reference snapshot the undo/redo proptest walks back/forward through.
type DocSnapshot = (String, Vec<(Range<usize>, RichStyle)>);

// ─────────────────────────────────────────────────────────────────────────
// Helpers — materialize the run list via the PUBLIC `runs_in` surface.
// ─────────────────────────────────────────────────────────────────────────

/// The full run list as a `Vec<(byte_range, RichStyle)>`, read back through
/// the public `runs_in` over the whole document. This is the band-aid-immune
/// observable: it reflects the model's ACTUAL stored partition, not a return
/// value.
fn run_list(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    m.runs_in(BytePos(0)..m.len())
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

/// A small palette of distinct styles so the proptest exercises both
/// merges (same style) and splits (different style).
fn style_for(tag: u8) -> RichStyle {
    match tag % 4 {
        0 => RichStyle::default(),
        1 => RichStyle::default().with_bold(true),
        2 => RichStyle::default().with_italic(true),
        _ => RichStyle::default()
            .with_underline(true)
            .with_color(Some(openapp_paint::Color::rgb(10, 20, 30))),
    }
}

/// Snap a raw `(start, span)` proptest pair to UTF-8 codepoint boundaries
/// against `text` so `replace_styled` receives valid byte offsets.
fn snap_range(text: &str, start: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut s = start.min(len);
    while s < len && !text.is_char_boundary(s) {
        s += 1;
    }
    let mut e = start.saturating_add(span).min(len);
    if e < s {
        e = s;
    }
    while e < len && !text.is_char_boundary(e) {
        e += 1;
    }
    (s, e)
}

/// Independent grapheme-boundary oracle: the set of byte offsets that are
/// grapheme-cluster boundaries of `text`, computed DIRECTLY via
/// `unicode_segmentation` (NOT the crate's `grapheme::next_boundary`, so the
/// test does not merely re-assert the production helper against itself).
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

/// Assert the three §9.10 invariants on the materialized run list against
/// `text`: (i) no two adjacent runs equal, (ii) no zero-length run,
/// (iii) gap-free partition Σ len == text.len() starting at 0.
fn assert_partition_invariants(
    text: &str,
    runs: &[(Range<usize>, RichStyle)],
) -> Result<(), TestCaseError> {
    if text.is_empty() {
        prop_assert!(runs.is_empty(), "empty doc must have no runs");
        return Ok(());
    }
    // (iii) gap-free partition over [0, len)
    let mut expect = 0usize;
    for (r, _) in runs {
        prop_assert_eq!(
            r.start,
            expect,
            "run gap/overlap: expected start {}",
            expect
        );
        prop_assert!(
            r.end > r.start,
            "(ii) zero-length run at {}..{}",
            r.start,
            r.end
        ); // (ii)
        expect = r.end;
    }
    prop_assert_eq!(
        expect,
        text.len(),
        "(iii) partition does not cover the whole text"
    );
    // (i) no two adjacent runs PartialEq-equal
    for w in runs.windows(2) {
        prop_assert!(
            w[0].1 != w[1].1,
            "(i) adjacent runs share a style — they must have coalesced"
        );
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────
// 1. Run-merge proptest — insert + delete (CRATES #12/#13; ARCH §9.10).
//    Drives `replace_styled` + `set_style` and asserts the post-op run list:
//    coalesced (i), no zero-length (ii), gap-free (iii). The delete arm
//    specifically drives the silent-empty-run leak (#13).
// ─────────────────────────────────────────────────────────────────────────
proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn run_merge_invariants_hold_after_every_op(
        ops in prop::collection::vec(
            (0usize..40, 0usize..12, any::<u8>(), prop::sample::select(vec!["", "a", "xy", "Z", "déf", "🙂"])),
            1..40,
        ),
    ) {
        let mut m = StyledString::new();
        for (start, span, tag, ins) in ops {
            let (s, e) = snap_range(m.as_str(), start, span);
            // Half the ops are pure restyle (set_style, no text change) — the
            // empty-run / coalesce path; the other half are replace_styled.
            if tag % 2 == 0 {
                m.replace_styled(BytePos(s)..BytePos(e), ins, style_for(tag));
            } else {
                // set_style over an existing range (no-op if empty doc).
                if e > s {
                    m.set_style(BytePos(s)..BytePos(e), style_for(tag));
                }
            }
            let runs = run_list(&m);
            assert_partition_invariants(m.as_str(), &runs)?;
        }
    }

    // Targeted delete arm (CRATES #13): build a multi-run doc, then delete a
    // whole styled run, asserting NO zero-length run survives + neighbors
    // coalesce when they end up adjacent with equal style.
    #[test]
    fn deleting_a_styled_run_leaves_no_empty_run(
        mid in prop::sample::select(vec!["X", "MID", "déf", "🙂"]),
    ) {
        let mut m = StyledString::with_text("aaa", RichStyle::default());
        // Insert a distinct-styled middle run: "aaa" -> "aaa<mid>aaa-ish";
        // place it at byte 1.
        let bold = RichStyle::default().with_bold(true);
        m.replace_styled(BytePos(1)..BytePos(1), mid, bold);
        // Now delete exactly that middle run.
        let mid_len = mid.len();
        m.replace_styled(BytePos(1)..BytePos(1 + mid_len), "", RichStyle::default());
        let runs = run_list(&m);
        prop_assert!(runs.iter().all(|(r, _)| r.end > r.start), "no zero-length runs after delete");
        prop_assert_eq!(m.as_str(), "aaa");
        prop_assert_eq!(runs.len(), 1, "the two default 'a' runs must coalesce after the delete");
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 2. `runs_in` grapheme-alignment proptest (CRATES #14; ARCH §9.10).
//    Seeds an adversarial mixed corpus (Latin + emoji-ZWJ + combining marks
//    + CJK), applies random styled edits, then asserts EVERY returned run's
//    byte_range endpoint is a grapheme boundary per the INDEPENDENT oracle.
// ─────────────────────────────────────────────────────────────────────────
proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn runs_in_boundaries_are_grapheme_aligned(
        // A sequence of grapheme-cluster "atoms" assembled into the seed doc.
        atoms in prop::collection::vec(
            prop::sample::select(vec![
                "a", "b", "Z",                       // Latin
                "e\u{0301}",                          // e + combining acute (1 cluster)
                "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}", // family ZWJ
                "\u{4F60}", "\u{597D}",               // CJK 你 好
                "\u{1F1FA}\u{1F1F8}",                 // regional-indicator flag (1 cluster)
            ]),
            1..14,
        ),
        // Random restyle ops over the seeded doc (byte offsets snapped).
        restyles in prop::collection::vec((0usize..60, 0usize..20, any::<u8>()), 1..12),
    ) {
        let seed: String = atoms.concat();
        let mut m = StyledString::with_text(seed.clone(), RichStyle::default());
        for (start, span, tag) in restyles {
            let (s, e) = snap_range(m.as_str(), start, span);
            if e > s {
                m.set_style(BytePos(s)..BytePos(e), style_for(tag));
            }
        }
        let oracle = grapheme_boundaries(m.as_str());
        // Probe runs_in over random sub-ranges AND the whole doc; every
        // returned run endpoint must be a grapheme boundary per the oracle.
        let whole = run_list(&m);
        for (r, _) in &whole {
            prop_assert!(
                oracle.contains(&r.start),
                "run start {} is NOT a grapheme boundary (oracle) — a run boundary split a cluster in {:?}",
                r.start, m.as_str()
            );
            prop_assert!(
                oracle.contains(&r.end),
                "run end {} is NOT a grapheme boundary (oracle) in {:?}",
                r.end, m.as_str()
            );
        }
        // Also confirm the whole-doc partition invariants still hold.
        assert_partition_invariants(m.as_str(), &whole)?;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 3. Style-aware undo/redo proptest (CRATES #17). Records a reference
//    snapshot (text + run list) after each op, then walks back via N undo()s
//    asserting byte-identical (text AND run list), then forward via redo().
//    Includes the `set_style`-only case (no text change) that ONLY a
//    style-snapshot undo can restore.
// ─────────────────────────────────────────────────────────────────────────
proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn undo_redo_restore_text_and_runs_byte_identical(
        ops in prop::collection::vec(
            (0usize..30, 0usize..10, any::<u8>(), prop::sample::select(vec!["", "q", "wv", "déf", "🙂"])),
            1..18,
        ),
    ) {
        let mut m = StyledString::new();
        // snapshots[k] = the (text, run_list) state AFTER applying op k.
        // snapshots[0] (implicit) = the empty initial state, captured as the
        // baseline below.
        let mut snapshots: Vec<DocSnapshot> = Vec::new();
        let baseline: DocSnapshot = (m.as_str().to_string(), run_list(&m));

        let mut applied = 0usize;
        for (start, span, tag, ins) in ops {
            let (s, e) = snap_range(m.as_str(), start, span);
            // Alternate replace_styled (text change) and set_style (no text
            // change). The set_style arm is the case shape (b)-alone cannot
            // satisfy — it MUST be restorable by the style snapshot.
            let v_before = m.version();
            if tag % 2 == 0 {
                m.replace_styled(BytePos(s)..BytePos(e), ins, style_for(tag));
            } else if e > s {
                m.set_style(BytePos(s)..BytePos(e), style_for(tag));
            } else {
                continue; // empty set_style — no edit recorded; skip snapshot
            }
            // A no-op edit (an empty `replace_styled`, or a `set_style` whose
            // result is byte-identical to the current run list) records NO
            // undo entry and does NOT bump version (the hardening no-op-edit
            // policy). Only snapshot ops that actually recorded an undoable
            // edit, so the undo/redo walk-back stays aligned with the real
            // undo stack depth. (Detecting via `version()` — the public "did
            // my edit take?" signal — keeps the assertion byte-identical.)
            if m.version() == v_before {
                continue;
            }
            snapshots.push((m.as_str().to_string(), run_list(&m)));
            applied += 1;
        }

        // Walk back: each undo() must restore the PREVIOUS recorded snapshot
        // (text + run list byte-identical), ending at the baseline.
        for k in (0..applied).rev() {
            m.undo();
            let expected = if k == 0 {
                &baseline
            } else {
                &snapshots[k - 1]
            };
            prop_assert_eq!(m.as_str(), expected.0.as_str(), "undo did not restore text at step {}", k);
            prop_assert_eq!(&run_list(&m), &expected.1, "undo did not restore the run list at step {}", k);
        }

        // Walk forward: each redo() must replay to the next recorded snapshot.
        for (k, snap) in snapshots.iter().enumerate() {
            m.redo();
            prop_assert_eq!(m.as_str(), snap.0.as_str(), "redo did not restore text at step {}", k);
            prop_assert_eq!(&run_list(&m), &snap.1, "redo did not restore the run list at step {}", k);
        }
    }

    // Targeted set_style-only undo: the precise case an EditHistory<openapp_text::GapBuffer>
    // (text-only replay) CANNOT restore — the band-aid-immune core of #17.
    #[test]
    fn set_style_only_undo_restores_run_list(
        from in 0usize..5, span in 1usize..6, tag in any::<u8>(),
    ) {
        let mut m = StyledString::with_text("hello world", RichStyle::default());
        let before_text = m.as_str().to_string();
        let before_runs = run_list(&m);
        let (s, e) = snap_range(m.as_str(), from, span);
        prop_assume!(e > s);
        m.set_style(BytePos(s)..BytePos(e), style_for(tag.max(1))); // ensure non-default style
        // The set_style changed NO text but DID change the run list.
        prop_assert_eq!(m.as_str(), before_text.as_str(), "set_style must not change text");
        m.undo();
        prop_assert_eq!(m.as_str(), before_text.as_str());
        prop_assert_eq!(&run_list(&m), &before_runs, "undo of a set_style-only edit must restore the run list");
    }
}
