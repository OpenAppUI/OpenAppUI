//! CONTRACT TEST — Triage Question 2: model storage + byte↔position mapping.
//!
//! PHILOSOPHY: every assertion below encodes what a CORRECT text editor's
//! MODEL LAYER *should* do — the intended contract — NOT what the code
//! currently happens to do. A correct-behavior assertion that goes RED has
//! LOCALIZED (part of) the bug in the model layer. If they all go GREEN, the
//! model is SOUND and the disagreement between the caret's visual position and
//! its resolved model byte lives ABOVE this layer (paragraph / hit-test /
//! visual mapping) — a surface reduction.
//!
//! The bug under investigation: clicking the Emoji line (L4) resolves to model
//! byte 187, which is inside the Japanese line (L2). This file drives the model
//! DIRECTLY with the exact playground seed and pins the storage + conversion
//! contract at every char boundary — especially across '\n' separators and the
//! multibyte CJK / emoji spans where the symptom manifests.
//!
//! Leave this file in place (do NOT commit / delete): the orchestrator collects
//! RED contract-tests as the fix's witnesses.

use openapp_text::caret::{BytePos, CaretPos};
use openapp_text::edit_history::EditHistory;
use openapp_text::model::TextModel;

/// The EXACT seed the text-playground editor is constructed with
/// (`examples/text-playground/src/lib.rs` `SEED_TEXTAREA`). Reproduced
/// verbatim so this contract test is self-contained and drives the model with
/// the byte-identical content the live bug reproduces on.
const SEED: &str = "\
English: The quick brown fox jumps over the lazy dog.
中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。
日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。
한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.
Emoji: 🦊 🐕 ✨";

/// Build the same undoable model the playground seeds its TextArea with.
fn seeded_model() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::from(SEED.to_string()))
}

/// Ground-truth constants computed by hand (see also the python oracle in the
/// triage scratchpad). These are the numbers a correct editor MUST agree with.
const TOTAL_BYTES: usize = 322;
const TOTAL_USV: usize = 186; // chars().count()
const NEWLINE_COUNT: usize = 4; // 5 logical lines → 4 separators
const LOGICAL_LINES: usize = 5;

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (a) — flat storage: the model stores exactly the seeded string,
// including EVERY '\n'. A correct editor's model is the source of truth; it
// must not drop, add, or mangle the line separators.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn a_model_stores_flat_text_including_every_newline() {
    let m = seeded_model();
    let len = m.len();
    assert_eq!(
        len,
        BytePos(TOTAL_BYTES),
        "CONTRACT(a): model byte-length must equal the seed's UTF-8 length"
    );
    let stored = m.text_slice(BytePos(0)..len);
    assert_eq!(
        stored.as_ref(),
        SEED,
        "CONTRACT(a): text_slice(0..len) must equal the exact seeded string, \
         byte-for-byte, including every '\\n' separator"
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (b) — the count of '\n' in the model equals (logical lines − 1).
// A correct editor stores logical lines separated by '\n'; the separator count
// is the invariant that ties the flat byte-buffer to its line structure.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn b_newline_count_equals_logical_lines_minus_one() {
    let m = seeded_model();
    let stored = m.text_slice(BytePos(0)..m.len());
    let n = stored.as_ref().matches('\n').count();
    assert_eq!(
        n, NEWLINE_COUNT,
        "CONTRACT(b): model must contain exactly {NEWLINE_COUNT} '\\n' bytes"
    );
    assert_eq!(
        n,
        LOGICAL_LINES - 1,
        "CONTRACT(b): '\\n' count must equal (logical lines − 1)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (c-i) — byte→pos→byte is the identity for EVERY char boundary.
// For any byte offset `b` that is a char boundary,
//     caret_pos_to_byte(byte_to_caret_pos(b)) == b.
// This is the load-bearing round-trip: a click resolves a byte, converts to a
// CaretPos for the caret signal, and any later byte read must recover the SAME
// byte. If this breaks anywhere — especially at a '\n' or inside a CJK/emoji
// span — the model can silently map a click to the wrong logical position.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn c_byte_to_pos_to_byte_is_identity_at_every_char_boundary() {
    let m = seeded_model();
    let text = m.text_slice(BytePos(0)..m.len()).into_owned();
    let len = text.len();

    let mut failures: Vec<String> = Vec::new();
    for b in 0..=len {
        if !text.is_char_boundary(b) {
            continue; // only char boundaries are addressable positions
        }
        let pos = m.byte_to_caret_pos(BytePos(b));
        let back = m.caret_pos_to_byte(pos);
        if back != BytePos(b) {
            let ctx: String = text[b..].chars().take(4).collect();
            failures.push(format!(
                "byte {b} → pos {} → byte {} (expected {b}); \
                 boundary is_newline={} nextchars={:?}",
                pos.0,
                back.0,
                text.as_bytes().get(b) == Some(&b'\n'),
                ctx
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "CONTRACT(c-i): byte→pos→byte must be the identity at EVERY char \
         boundary. {} boundary(ies) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (c-ii) — pos→byte→pos is the identity for EVERY USV index
// 0..=usv_len. For any caret position `p`,
//     byte_to_caret_pos(caret_pos_to_byte(p)) == p.
// The other direction of the invertibility contract. A click's byte is turned
// into a CaretPos and stored on the Caret signal; the reverse walk back to a
// CaretPos (e.g. for rendering / clamping) must be stable.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn c_pos_to_byte_to_pos_is_identity_for_every_usv() {
    let m = seeded_model();
    let usv_len = m.text_slice(BytePos(0)..m.len()).chars().count();
    assert_eq!(
        usv_len, TOTAL_USV,
        "sanity: seed USV count must be {TOTAL_USV}"
    );

    let mut failures: Vec<String> = Vec::new();
    for p in 0..=usv_len {
        let b = m.caret_pos_to_byte(CaretPos(p));
        let back = m.byte_to_caret_pos(b);
        if back != CaretPos(p) {
            failures.push(format!(
                "pos {p} → byte {} → pos {} (expected {p})",
                b.0, back.0
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "CONTRACT(c-ii): pos→byte→pos must be the identity for EVERY USV index \
         0..={usv_len}. {} index(es) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (c-iii) — the conversions never straddle a '\n' incorrectly.
// The Emoji-line click resolves to byte 187 (inside the JAPANESE line). A
// correct model, given the CaretPos that the byte-187 boundary maps to, must
// map it back to a byte in the SAME logical line — never jump lines. This
// asserts the per-line coherence of the byte↔pos mapping directly, which is the
// exact property the reported symptom would violate IF the model were the
// culprit.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn c_conversions_stay_within_the_logical_line_of_the_byte() {
    let m = seeded_model();
    let text = m.text_slice(BytePos(0)..m.len()).into_owned();

    // Byte range of each logical line (exclusive of the trailing '\n').
    let mut line_spans: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch == '\n' {
            line_spans.push((start, i));
            start = i + 1;
        }
    }
    line_spans.push((start, text.len()));
    assert_eq!(
        line_spans.len(),
        LOGICAL_LINES,
        "sanity: {LOGICAL_LINES} logical lines"
    );

    // For every char boundary, the round-tripped byte must land in the same
    // logical line the original byte belonged to.
    let line_of = |b: usize| -> usize {
        for (li, &(s, e)) in line_spans.iter().enumerate() {
            // A boundary at the line's end (== e, the '\n' position) belongs to
            // this line's tail; a boundary at the start of the next line (s of
            // li+1) belongs to that next line. Attribute the '\n' byte itself to
            // the line it terminates.
            if b >= s && b <= e {
                return li;
            }
        }
        line_spans.len() - 1
    };

    let mut failures: Vec<String> = Vec::new();
    for b in 0..=text.len() {
        if !text.is_char_boundary(b) {
            continue;
        }
        let pos = m.byte_to_caret_pos(BytePos(b));
        let back = m.caret_pos_to_byte(pos).0;
        // Boundaries that sit exactly on a line seam (the '\n' byte or the
        // first byte of the next line) are legitimately shared; only flag a
        // round-trip that moves to a *different, non-adjacent* byte.
        if back != b {
            failures.push(format!(
                "byte {b} (line {}) round-tripped to byte {back} (line {})",
                line_of(b),
                line_of(back)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "CONTRACT(c-iii): a char-boundary byte and its round-trip must be equal \
         (hence in the same logical line). {} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (c-iv) — the specific reported byte 187 is sound in the model.
// The symptom names byte 187. In a correct model, byte 187 is a char boundary
// (start of '者'), sits in the Japanese line, and round-trips to itself. If THIS
// passes, the model correctly represents the very byte the bug misattributes —
// so the mis-mapping is NOT introduced by the model's storage/conversion.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn c_reported_byte_187_is_a_sound_boundary_in_the_japanese_line() {
    let m = seeded_model();
    let text = m.text_slice(BytePos(0)..m.len()).into_owned();

    assert!(
        text.is_char_boundary(187),
        "CONTRACT(c-iv): byte 187 must be a valid char boundary"
    );
    // Japanese line span is bytes 129..220.
    assert!(
        (129..220).contains(&187),
        "CONTRACT(c-iv): byte 187 lies within the Japanese line's byte span"
    );
    let pos = m.byte_to_caret_pos(BytePos(187));
    let back = m.caret_pos_to_byte(pos);
    assert_eq!(
        back,
        BytePos(187),
        "CONTRACT(c-iv): byte 187 must round-trip to itself through the model"
    );
    // And it must NOT resolve into the Emoji line (bytes 302..322): the model
    // does not conflate the Japanese byte with the Emoji line.
    assert!(
        back.0 < 302,
        "CONTRACT(c-iv): byte 187 must not map into the Emoji line's byte span"
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (d-i) — prev/next_boundary land on VALID char boundaries and are
// mutually inverse across the whole document. These are grapheme-cluster steps
// (per the grapheme module contract): stepping must never yield a mid-codepoint
// byte, and next→prev / prev→next must return to the same boundary.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn d_boundary_steps_are_valid_and_mutually_inverse() {
    let m = seeded_model();
    let text = m.text_slice(BytePos(0)..m.len()).into_owned();
    let len = text.len();

    let mut failures: Vec<String> = Vec::new();

    // Walk the whole document forward via next_boundary from 0; every stop must
    // be a valid char boundary, strictly increasing, and reversible.
    let mut cur = 0usize;
    let mut guard = 0usize;
    while cur < len {
        let next = m.next_boundary(BytePos(cur)).0;
        if next <= cur {
            failures.push(format!("next_boundary({cur}) = {next} did not advance"));
            break;
        }
        if !text.is_char_boundary(next) {
            failures.push(format!(
                "next_boundary({cur}) = {next} is NOT a char boundary"
            ));
        }
        // Reversibility: stepping back from a boundary reached by a single
        // forward step must return to the origin boundary.
        let back = m.prev_boundary(BytePos(next)).0;
        if back != cur {
            failures.push(format!(
                "prev_boundary(next_boundary({cur})={next}) = {back} (expected {cur})"
            ));
        }
        cur = next;
        guard += 1;
        assert!(guard < 10_000, "boundary walk runaway");
    }

    assert!(
        failures.is_empty(),
        "CONTRACT(d-i): boundary steps must stay on valid char boundaries and \
         be mutually inverse. {} failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ─────────────────────────────────────────────────────────────────────
// CONTRACT (d-ii) — boundary navigation treats '\n' as its own step and never
// merges it into an adjacent cluster. A correct editor lets the caret rest
// immediately before and immediately after each '\n' (so a click at the start
// of a line and the end of the previous line are distinct positions). Assert
// that both sides of every '\n' are reachable boundaries.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn d_newline_has_reachable_boundaries_on_both_sides() {
    let m = seeded_model();
    let text = m.text_slice(BytePos(0)..m.len()).into_owned();

    let mut failures: Vec<String> = Vec::new();
    for (i, ch) in text.char_indices() {
        if ch != '\n' {
            continue;
        }
        // Position just before the '\n' (end of the preceding line) and just
        // after it (start of the next line) must both be valid boundaries and
        // must be distinct.
        let before = i; // boundary at the '\n' byte = end of prior line
        let after = i + 1; // boundary after the '\n' = start of next line
        if !text.is_char_boundary(before) {
            failures.push(format!("byte {before} (before '\\n') not a boundary"));
        }
        if !text.is_char_boundary(after) {
            failures.push(format!("byte {after} (after '\\n') not a boundary"));
        }
        // next_boundary from `before` must step OVER exactly the '\n' to `after`
        // (the '\n' is a single-byte grapheme cluster; it must not be swallowed
        // into the neighbouring text cluster).
        let stepped = m.next_boundary(BytePos(before)).0;
        if stepped != after {
            failures.push(format!(
                "next_boundary({before}) = {stepped}, expected {after} \
                 (should step over the single '\\n' cluster)"
            ));
        }
        // Round-trip through the USV conversion at both seam boundaries.
        for &seam in &[before, after] {
            let p = m.byte_to_caret_pos(BytePos(seam));
            let rt = m.caret_pos_to_byte(p).0;
            if rt != seam {
                failures.push(format!(
                    "seam byte {seam} round-tripped to {rt} through USV conversion"
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "CONTRACT(d-ii): each '\\n' must be its own reachable single-byte \
         cluster with distinct boundaries on both sides. {} failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
