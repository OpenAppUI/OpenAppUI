//! **TRIAGE QUESTION 3 — Are overflow/soft-wrap line breaks deterministic, and
//! how do wrapped rows merge with the logical line below?**
//!
//! This file encodes the CORRECT CONTRACT for the SEED paragraph at width 409
//! and RUNS it. Every assertion states "what SHOULD be true" for a text editor;
//! a RED assertion has LOCALIZED (part of) the caret-model-disagreement bug to
//! the byte→visual-row mapping layer.
//!
//! The TRUE-position ORACLE is `glyph_boxes_for_test` (Skia `get_rects_for_range`
//! coordinate mapping) — NOT `line_range` / `LineMetrics` (documented-unreliable
//! for wrapped CJK). Each byte's true visual-row-y = the smallest-`left` glyph
//! box's `top` for that byte's grapheme (the byte's own leading edge on its row;
//! a line-START byte's grapheme range can also surface an upstream-affinity box
//! on the PREVIOUS row at a larger `left`, which we discard).
//!
//! Sub-contracts (from the triage question):
//!   (a) MONOTONICITY — as byte offset increases, true visual-row-y is
//!       NON-DECREASING (later text never renders ABOVE earlier text).
//!   (b) SINGLE-LINE ROWS — each byte belongs to exactly one visual row, and a
//!       visual row's byte span lies ENTIRELY within one logical line (a
//!       soft-wrap row never merges bytes across a '\n').
//!   (c) LINE COUNT — line_count() == the number of distinct visual-row-y values
//!       from the true oracle.
//!   (d) LINE RANGE — line_range(i) is char-boundary-safe, contiguous,
//!       non-overlapping, and abuts its neighbor for every i.
//!   (e) LINE BOX — line_box_for_byte(b).top == the TRUE row-y of byte b for
//!       EVERY byte, including the deep Japanese wrap byte 187, and the
//!       Korean/Emoji line-start bytes 221 / 302 (the trace showed both
//!       reporting y=93.0 — a collapse/monotonicity violation).
//!
//! Font-flakiness guard: geometry assertions skip on a fontless host.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// The multi-script editor seed (mirrors `text-playground`'s `SEED_TEXTAREA`).
/// Logical-line byte ranges (verified): L0 English [0..53), L1 Chinese [54..128),
/// L2 Japanese [129..220), L3 Korean [221..301), L4 Emoji [302..322).
/// '\n' bytes at 53, 128, 220, 301.
const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";

/// The campaign editor-well width (the exact width the user's editor lays out at).
const WRAP_W: f32 = 409.0;

/// The '\n' byte offsets in SEED (logical-line terminators).
const NEWLINES: [usize; 4] = [53, 128, 220, 301];

/// Logical-line [start, end) byte ranges (end EXCLUSIVE of the '\n').
const LOGICAL_LINES: [(usize, usize); 5] = [
    (0, 53),    // L0 English
    (54, 128),  // L1 Chinese
    (129, 220), // L2 Japanese  (soft-wraps into 2 visual rows)
    (221, 301), // L3 Korean
    (302, 322), // L4 Emoji
];

/// Which logical line owns a byte (index into LOGICAL_LINES), or None for a '\n'.
fn logical_line_of(byte: usize) -> Option<usize> {
    LOGICAL_LINES
        .iter()
        .position(|&(s, e)| byte >= s && byte < e)
}

fn shape(text: &str, width: f32) -> LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    engine.layout(text, &style, width, openapp_geo::LayoutDirection::Ltr)
}

fn host_has_real_font(para: &LaidOutParagraph) -> bool {
    let w = para.intrinsic_size().width;
    let h = para.caret_rect(BytePos(0)).size.height;
    w > 0.0 && h > 0.0
}

/// The TRUE visual-row TOP-Y of `byte` from its actual rendered glyph box —
/// INDEPENDENT of `line_range` / `line_box_for_byte` / `caret_rect`.
///
/// Reads Skia's `get_rects_for_range` for the byte's grapheme `[byte, next)` and
/// takes the box with the SMALLEST `left` (the byte's own leading edge on its
/// row). Returns `None` only when the grapheme produces NO box (a genuinely
/// unshaped scalar, e.g. Korean/emoji on a host without a covering face) — those
/// have no glyph to frame.
fn true_row_y(para: &LaidOutParagraph, text: &str, byte: usize) -> Option<f32> {
    let mut next = byte + 1;
    while next < text.len() && !text.is_char_boundary(next) {
        next += 1;
    }
    let boxes = para.glyph_boxes_for_test(byte, next.min(text.len()));
    boxes
        .iter()
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal))
        .map(|r| r.1) // .1 == top
}

/// Cluster all shaped bytes' true row-tops into DISTINCT rows. Two tops within
/// ROW_EPS are the same row; the cluster's MIN is the row top. Returns the sorted
/// distinct row tops.
fn distinct_row_tops(para: &LaidOutParagraph, text: &str) -> Vec<f32> {
    const ROW_EPS: f32 = 8.0; // < min row advance (~14px for 14px font)
    let mut tops: Vec<f32> = Vec::new();
    for byte in 0..text.len() {
        if !text.is_char_boundary(byte) {
            continue;
        }
        if let Some(t) = true_row_y(para, text, byte) {
            match tops.iter_mut().find(|c| (**c - t).abs() < ROW_EPS) {
                Some(c) => {
                    if t < *c {
                        *c = t;
                    }
                }
                None => tops.push(t),
            }
        }
    }
    tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
    tops
}

/// The TRUE top of the visual row `byte` renders on: its row cluster's top
/// (`tops` from [`distinct_row_tops`]). A glyph's own tight top differs per
/// font within one row (a Latin capital's top lies below an emoji's on the
/// same row), so the row's top — not each glyph's — is the row-y (card
/// w5-152).
fn true_row_top(para: &LaidOutParagraph, text: &str, byte: usize, tops: &[f32]) -> Option<f32> {
    true_row_y(para, text, byte).map(|y| tops[row_index_of(y, tops)])
}

/// The row-cluster index a byte's glyph falls in (0 = topmost row). None for an
/// unshaped byte.
fn row_index_of(true_y: f32, tops: &[f32]) -> usize {
    tops.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (**a - true_y)
                .abs()
                .partial_cmp(&(**b - true_y).abs())
                .unwrap()
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

// ===========================================================================
// (a) MONOTONICITY — later text never renders ABOVE earlier text.
// ===========================================================================
#[test]
fn q3a_true_row_y_is_monotone_nondecreasing_over_bytes() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let mut prev_y: Option<(usize, f32)> = None;
    let mut violations: Vec<String> = Vec::new();
    // w5-152: the row's top.
    let tops = distinct_row_tops(&para, SEED);
    for byte in 0..SEED.len() {
        if !SEED.is_char_boundary(byte) {
            continue;
        }
        let Some(y) = true_row_top(&para, SEED, byte, &tops) else {
            continue;
        };
        if let Some((pb, py)) = prev_y {
            // 1px slack absorbs sub-pixel tight-top jitter WITHIN a row; a real
            // "renders above earlier text" is a whole negative row advance.
            if y < py - 1.0 {
                violations.push(format!(
                    "byte {byte} (row-y {y:.2}) renders ABOVE earlier byte {pb} (row-y {py:.2}), Δ={:.2}px",
                    y - py
                ));
            }
        }
        prev_y = Some((byte, y));
    }
    assert!(
        violations.is_empty(),
        "MONOTONICITY VIOLATED — later text renders above earlier text at {} byte(s):\n  {}",
        violations.len(),
        violations.join("\n  ")
    );
}

// ===========================================================================
// (b) SINGLE-LINE ROWS — a visual row's bytes lie entirely within ONE logical
//     line: no soft-wrap row merges bytes across a '\n'. Assert via the ORACLE:
//     every two bytes on the same row-cluster must share a logical line.
// ===========================================================================
#[test]
fn q3b_each_visual_row_stays_within_one_logical_line() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let tops = distinct_row_tops(&para, SEED);
    // For each row cluster, collect the set of logical lines its shaped bytes
    // belong to. A correct layout yields exactly ONE logical line per row.
    let mut row_logical: Vec<Option<usize>> = vec![None; tops.len()];
    let mut merges: Vec<String> = Vec::new();
    for byte in 0..SEED.len() {
        if !SEED.is_char_boundary(byte) {
            continue;
        }
        let Some(y) = true_row_y(&para, SEED, byte) else {
            continue;
        };
        let Some(ll) = logical_line_of(byte) else {
            continue; // a '\n' byte — not content
        };
        let ri = row_index_of(y, &tops);
        match row_logical[ri] {
            None => row_logical[ri] = Some(ll),
            Some(existing) if existing != ll => merges.push(format!(
                "visual row {ri} (y≈{:.1}) contains bytes from logical line {existing} AND {ll} (byte {byte}) — a soft-wrap row merged across a '\\n'",
                tops[ri], existing = existing, ll = ll, byte = byte, ri = ri
            )),
            _ => {}
        }
    }
    assert!(
        merges.is_empty(),
        "ROW/LOGICAL-LINE MERGE — a visual row spans two logical lines at {} row(s):\n  {}",
        merges.len(),
        merges.join("\n  ")
    );
}

// ===========================================================================
// (c) LINE COUNT — line_count() == number of distinct visual-row-y from oracle.
// ===========================================================================
#[test]
fn q3c_line_count_equals_distinct_oracle_rows() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let tops = distinct_row_tops(&para, SEED);
    let reported = para.line_count();
    assert_eq!(
        reported,
        tops.len(),
        "LINE COUNT MISMATCH — line_count() = {reported} but the true oracle finds \
         {} distinct visual rows at tops {:?}. The reported visual-row count \
         disagrees with what actually renders.",
        tops.len(),
        tops.iter().map(|t| format!("{t:.1}")).collect::<Vec<_>>()
    );
}

// ===========================================================================
// (d) LINE RANGE — line_range(i) is char-boundary-safe, contiguous,
//     non-overlapping, abutting; and NEVER crosses a '\n' into the next
//     logical line's content.
// ===========================================================================
#[test]
fn q3d_line_ranges_are_boundary_safe_and_abut() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let n = para.line_count();
    assert!(n >= 5, "internal: SEED must be >=5 visual rows (got {n})");
    let mut problems: Vec<String> = Vec::new();
    let mut prev_end: Option<usize> = None;
    for i in 0..n {
        let r = para.line_range(i);
        // char-boundary-safe endpoints
        if !SEED.is_char_boundary(r.start) {
            problems.push(format!(
                "line_range({i}).start = {} is NOT a char boundary",
                r.start
            ));
        }
        if !SEED.is_char_boundary(r.end) {
            problems.push(format!(
                "line_range({i}).end = {} is NOT a char boundary",
                r.end
            ));
        }
        // well-formed
        if r.start > r.end {
            problems.push(format!(
                "line_range({i}) = {}..{} is inverted",
                r.start, r.end
            ));
        }
        // abut its predecessor (contiguous, non-overlapping)
        if let Some(pe) = prev_end {
            if r.start != pe {
                problems.push(format!(
                    "line_range({i}).start = {} does NOT abut previous line's end = {pe} (gap/overlap of {})",
                    r.start,
                    r.start as isize - pe as isize
                ));
            }
        }
        // never spans a '\n' into the next logical line's content: the range must
        // contain at most ONE '\n' and only as its terminator (last byte).
        let interior_nls: Vec<usize> = NEWLINES
            .iter()
            .cloned()
            .filter(|&nl| nl >= r.start && nl < r.end && nl + 1 < r.end)
            .collect();
        if !interior_nls.is_empty() {
            problems.push(format!(
                "line_range({i}) = {}..{} spans past interior '\\n'(s) at {:?} — it crosses a hard newline into the next logical line",
                r.start, r.end, interior_nls
            ));
        }
        prev_end = Some(r.end);
    }
    assert!(
        problems.is_empty(),
        "LINE RANGE contract violated ({} problem(s)):\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

// ===========================================================================
// (e) LINE BOX — line_box_for_byte(b).top == the TRUE row-y of byte b for EVERY
//     byte, including deep Japanese wrap byte 187 and line-start bytes 221 / 302
//     (the trace: Korean 221 and Emoji 302 both reported y=93.0). SWEEP the whole
//     paragraph, then SPOTLIGHT the trace bytes with a stricter, named report.
// ===========================================================================
#[test]
fn q3e_line_box_top_matches_true_oracle_for_every_byte() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    // TOL: line_box.top (= baseline - ascent, the ROW top) sits at or a hair
    // above the glyph tight-top; 4px absorbs that gap + jitter without admitting
    // a whole-row error (>= ~14px for the 14px font).
    const TOL: f32 = 4.0;
    let tops = distinct_row_tops(&para, SEED);
    let mut detachments: Vec<String> = Vec::new();
    for byte in 0..SEED.len() {
        if !SEED.is_char_boundary(byte) {
            continue;
        }
        let Some(row_y) = true_row_y(&para, SEED, byte) else {
            continue;
        };
        // Snap the oracle to its row-cluster top so the reference is the ROW top,
        // not this glyph's individual tight-top.
        let ri = row_index_of(row_y, &tops);
        let row_top = tops[ri];
        let Some((box_top, _adv)) = para.line_box_for_byte(BytePos(byte)) else {
            detachments.push(format!(
                "byte {byte}: line_box_for_byte returned None (true row-y {row_top:.2})"
            ));
            continue;
        };
        if (box_top - row_top).abs() >= TOL {
            let ll = logical_line_of(byte)
                .map(|i| format!("L{i}"))
                .unwrap_or_else(|| "\\n".into());
            detachments.push(format!(
                "byte {byte} ({ll}): line_box.top = {box_top:.2} but TRUE row-y = {row_top:.2} (Δ={:.2}px) — caret framed on the WRONG visual row",
                box_top - row_top
            ));
        }
    }
    assert!(
        detachments.is_empty(),
        "LINE BOX row DETACHMENT at {} byte(s):\n  {}",
        detachments.len(),
        detachments.join("\n  ")
    );
}

// ---------------------------------------------------------------------------
// (e-spotlight) The three bytes the live trace named: 187 (Japanese deep wrap),
// 221 (Korean line start), 302 (Emoji line start). Assert their line boxes land
// on THREE DISTINCT, correctly-ORDERED rows (Japanese-2nd-row < Korean < Emoji)
// and match the oracle. The trace's "221 and 302 both y=93.0" is exactly a
// COLLAPSE of Korean and Emoji onto one row — this test names it.
// ---------------------------------------------------------------------------
#[test]
fn q3e_spotlight_trace_bytes_187_221_302_distinct_rows() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    // w5-152: the row's top.
    let tops = distinct_row_tops(&para, SEED);
    let oracle = |b: usize| true_row_top(&para, SEED, b, &tops);
    let box_top = |b: usize| para.line_box_for_byte(BytePos(b)).map(|(t, _)| t);

    // Oracle truth for each byte (skip any genuinely unshaped one — but these are
    // CJK/Latin covered on the test host, so all should be Some).
    let (o187, o221, o302) = (oracle(187), oracle(221), oracle(302));
    eprintln!(
        "ORACLE  byte187(者,L2)={:?}  byte221(한,L3)={:?}  byte302(E,L4)={:?}",
        o187, o221, o302
    );
    let (b187, b221, b302) = (box_top(187), box_top(221), box_top(302));
    eprintln!(
        "line_box byte187={:?}  byte221={:?}  byte302={:?}",
        b187, b221, b302
    );

    // The three bytes are on three DIFFERENT logical lines that render on three
    // DIFFERENT visual rows, in top-to-bottom order. Assert on the ORACLE first
    // (localizes whether the geometry itself collapses) then on line_box.
    if let (Some(a), Some(b), Some(c)) = (o187, o221, o302) {
        assert!(
            a < b - 1.0,
            "ORACLE COLLAPSE: Japanese byte 187 row-y {a:.2} is NOT above Korean byte 221 row-y {b:.2}"
        );
        assert!(
            b < c - 1.0,
            "ORACLE COLLAPSE: Korean byte 221 row-y {b:.2} is NOT above Emoji byte 302 row-y {c:.2} \
             — the trace's '221 and 302 both y=93.0' collapse"
        );
    }

    match (b187, b221, b302) {
        (Some(a), Some(b), Some(c)) => {
            assert!(
                a < b - 1.0,
                "LINE BOX COLLAPSE: line_box(187 Japanese).top {a:.2} NOT above line_box(221 Korean).top {b:.2}"
            );
            assert!(
                b < c - 1.0,
                "LINE BOX COLLAPSE: line_box(221 Korean).top {b:.2} NOT above line_box(302 Emoji).top {c:.2} \
                 — Korean and Emoji collapse onto one visual row (the trace's y=93.0 both)"
            );
            // And each matches its oracle.
            const TOL: f32 = 4.0;
            for (name, obox, oor) in [("187", a, o187), ("221", b, o221), ("302", c, o302)] {
                if let Some(oy) = oor {
                    assert!(
                        (obox - oy).abs() < TOL,
                        "byte {name}: line_box.top {obox:.2} disagrees with oracle row-y {oy:.2} (Δ={:.2})",
                        obox - oy
                    );
                }
            }
        }
        other => panic!("line_box_for_byte returned None for a shaped trace byte: {other:?}"),
    }
}
