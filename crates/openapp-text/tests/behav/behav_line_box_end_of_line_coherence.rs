//! **The end-of-line-caret detachment (council coherence lens, BLOCK on BUG2).**
//!
//! [`LaidOutParagraph::line_box_for_byte`] is the SSOT both caret paint sites
//! (widget `TextArea::paint` + the damage-sliver `caret_sliver_local_lined`)
//! consult for the caret's vertical placement. For a `\n` TERMINATOR byte — the
//! end-of-line caret position (End key, click past a line's right edge, or
//! typing to end-of-line before pressing Enter — the single MOST COMMON caret
//! position) — Skia's per-line covering ranges leave that `\n` byte UNCOVERED
//! (line k's snapped end stops AT the `\n`; line k+1 starts one PAST it), so the
//! containing-line loop finds no match and falls through to `metrics.last()`.
//! RESULT: the end-of-line caret on any non-last line resolves to the LAST
//! line's box — it paints 1..N rows BELOW where it belongs.
//!
//! [`LaidOutParagraph::caret_rect`] resolves the SAME `\n` byte CORRECTLY (it
//! forwards `get_rects_for_range(byte..byte+1)` to Skia, which returns the box
//! at the END of the line the `\n` terminates). `caret_rect` is therefore the
//! reference: for every char-boundary byte, `line_box_for_byte(byte).top` must
//! frame the SAME visual row `caret_rect(byte).origin.y` sits on — i.e. the two
//! must agree to within one line advance.
//!
//! ## Witnesses
//!
//! * `ascii_end_of_each_line_frames_its_own_row` — the plain ASCII doc
//!   `"alpha\nbravo\ncharlie"`: for the terminator byte of every non-last line
//!   (byte 5 = end of "alpha", byte 11 = end of "bravo") the line box must frame
//!   the row `caret_rect` puts the caret on, NOT the last ("charlie") row.
//! * `ascii_every_char_boundary_line_box_agrees_with_caret_rect` — the strong
//!   form: EVERY char-boundary byte's `line_box_for_byte` frames the same row as
//!   `caret_rect`.
//! * `seed_every_char_boundary_line_box_overlaps_caret_rect_band` — the CJK
//!   SEED (multi-script, soft-wrapping): every char-boundary byte's line box
//!   overlaps its `caret_rect` glyph band. The council found detachment at the
//!   `\n` bytes 53 / 92 / 132's neighbourhood (the line terminators).
//!
//! Font-flakiness guard (mirrors `behav_wrap_hittest_no_cross_newline.rs`):
//! geometry assertions skip on a fontless host (zero-advance shaping).

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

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

/// The visual-row index of `byte` per `line_range` (the char-boundary-safe,
/// no-cross-newline covering ranges). This is the ground-truth row assignment;
/// unlike `caret_rect` it never degenerates to a zero box on a host-font glyph
/// Skia declines to emit a tight rect for.
fn row_of_byte(para: &LaidOutParagraph, byte: usize) -> usize {
    let n = para.line_count();
    // The line whose [start, end) covers `byte`; a terminator / gap byte binds
    // to the line whose INCLUSIVE end it equals (the line it terminates).
    let mut inclusive: Option<usize> = None;
    for l in 0..n {
        let r = para.line_range(l);
        if byte >= r.start && byte < r.end {
            return l;
        }
        if byte >= r.start && byte == r.end {
            inclusive = Some(l);
        }
    }
    inclusive.unwrap_or(n.saturating_sub(1))
}

/// The line box `top` of `byte`'s containing row, resolved via a
/// KNOWN-non-terminator interior byte of that row (its start), so the reference
/// never depends on the byte under test.
fn expected_row_top(para: &LaidOutParagraph, byte: usize) -> (f32, f32) {
    let row = row_of_byte(para, byte);
    let start = para.line_range(row).start;
    para.line_box_for_byte(BytePos(start)).unwrap_or_else(|| {
        panic!("internal: line_box_for_byte(row {row} start {start}) returned None")
    })
}

/// Assert `line_box_for_byte(byte)` frames the SAME visual row `byte` belongs to
/// (per `line_range`): its `top` must equal the row's `top` to within one line
/// advance (rows never share a top; a full-row detachment — the terminator-byte
/// bug — makes them differ by a whole row).
fn assert_line_box_frames_own_row(para: &LaidOutParagraph, byte: usize, ctx: &str) {
    let (row_top, row_h) = expected_row_top(para, byte);
    let (box_top, box_h) = para
        .line_box_for_byte(BytePos(byte))
        .unwrap_or_else(|| panic!("{ctx}: line_box_for_byte(byte {byte}) returned None"));
    let advance = row_h.max(box_h).max(1.0);
    assert!(
        (box_top - row_top).abs() < advance,
        "{ctx}: line_box_for_byte(byte {byte}).top = {box_top:.2} is detached \
         from its own visual row's top = {row_top:.2} by {:.2}px (>= one line \
         advance {advance:.2}). The line box frames a DIFFERENT visual row than \
         the byte belongs to: the SSOT caret paints on the wrong line. A \
         line-terminator / uncovered gap byte must resolve to the line it \
         terminates (as caret_rect already does), not fall through to the last \
         line.",
        (box_top - row_top).abs(),
    );
}

/// For a byte whose `caret_rect` is NON-degenerate (Skia emitted a real tight
/// box), cross-check that `line_box_for_byte` and `caret_rect` land on the SAME
/// row — `caret_rect` is the council-named reference for the `\n` terminators.
fn assert_line_box_agrees_with_caret_rect(para: &LaidOutParagraph, byte: usize, ctx: &str) {
    let cr = para.caret_rect(BytePos(byte));
    // Skip the cross-check when caret_rect degenerated to a zero box (some host
    // fonts yield no tight rect for a given glyph): it is not a valid row
    // reference then. `assert_line_box_frames_own_row` still covers that byte.
    if cr.size.height <= 0.0 {
        return;
    }
    let (box_top, box_h) = para
        .line_box_for_byte(BytePos(byte))
        .unwrap_or_else(|| panic!("{ctx}: line_box_for_byte(byte {byte}) returned None"));
    let advance = box_h.max(1.0);
    assert!(
        (box_top - cr.origin.y).abs() < advance,
        "{ctx}: line_box_for_byte(byte {byte}).top = {box_top:.2} disagrees with \
         caret_rect(byte {byte}).origin.y = {:.2} by {:.2}px (>= one line advance \
         {advance:.2}). The SSOT line box and the reference caret_rect place the \
         caret on DIFFERENT rows.",
        cr.origin.y,
        (box_top - cr.origin.y).abs(),
    );
}

// ---------------------------------------------------------------------------
// ASCII — end of each non-last line frames its OWN row, not the last row.
// ---------------------------------------------------------------------------
#[test]
fn ascii_end_of_each_line_frames_its_own_row() {
    // "alpha" 0..5, '\n' @5; "bravo" 6..11, '\n' @11; "charlie" 12..19.
    const DOC: &str = "alpha\nbravo\ncharlie";
    let para = shape(DOC, 1000.0); // wide: no soft wrap, 3 visual == 3 logical lines
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    assert_eq!(
        para.line_count(),
        3,
        "internal: DOC must lay out as 3 lines"
    );

    // The terminator byte of every NON-LAST line — the end-of-line caret.
    let end_alpha = 5usize; // '\n' terminating "alpha" (line 0)
    let end_bravo = 11usize; // '\n' terminating "bravo" (line 1)
    assert_eq!(&DOC[end_alpha..end_alpha + 1], "\n");
    assert_eq!(&DOC[end_bravo..end_bravo + 1], "\n");

    // Sanity: caret_rect (the reference) already puts these on rows 0 and 1.
    let y_line0 = para.caret_rect(BytePos(0)).origin.y;
    let y_line1 = para.caret_rect(BytePos(6)).origin.y;
    let y_line2 = para.caret_rect(BytePos(12)).origin.y;
    assert!(
        y_line1 > y_line0 + 1.0 && y_line2 > y_line1 + 1.0,
        "internal: the three rows must be vertically distinct \
         (y0={y_line0:.2}, y1={y_line1:.2}, y2={y_line2:.2})"
    );
    assert!(
        (para.caret_rect(BytePos(end_alpha)).origin.y - y_line0).abs() < 1.0,
        "internal: caret_rect(5) (End on 'alpha') is on row 0 — the reference"
    );
    assert!(
        (para.caret_rect(BytePos(end_bravo)).origin.y - y_line1).abs() < 1.0,
        "internal: caret_rect(11) (End on 'bravo') is on row 1 — the reference"
    );

    // THE BUG: line_box_for_byte must frame the SAME row — both against the
    // byte's own visual row AND against the non-degenerate caret_rect reference.
    assert_line_box_frames_own_row(&para, end_alpha, "ascii End-of-line-0");
    assert_line_box_frames_own_row(&para, end_bravo, "ascii End-of-line-1");
    assert_line_box_agrees_with_caret_rect(&para, end_alpha, "ascii End-of-line-0");
    assert_line_box_agrees_with_caret_rect(&para, end_bravo, "ascii End-of-line-1");
}

// ---------------------------------------------------------------------------
// ASCII — the strong form: every char-boundary byte agrees with caret_rect.
// ---------------------------------------------------------------------------
#[test]
fn ascii_every_char_boundary_line_box_agrees_with_caret_rect() {
    const DOC: &str = "alpha\nbravo\ncharlie";
    let para = shape(DOC, 1000.0);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    for byte in 0..=DOC.len() {
        if !DOC.is_char_boundary(byte) {
            continue;
        }
        assert_line_box_frames_own_row(&para, byte, "ascii all-boundaries");
        assert_line_box_agrees_with_caret_rect(&para, byte, "ascii all-boundaries");
    }
}

// ---------------------------------------------------------------------------
// CJK SEED — every char-boundary byte's line box overlaps its caret_rect band.
// ---------------------------------------------------------------------------
#[test]
fn seed_every_char_boundary_line_box_overlaps_caret_rect_band() {
    // The multi-script editor seed (mirrors text-playground's SEED_TEXTAREA).
    const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";
    // A width at which the Chinese line soft-wraps (the campaign's editor well).
    let para = shape(SEED, 409.0);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    // Precondition: genuine multi-line layout (>=5 logical lines present).
    assert!(
        para.line_count() >= 5,
        "internal: SEED must lay out as >=5 visual lines (got {})",
        para.line_count()
    );

    // Every char-boundary byte's line box must frame its own visual row. The
    // council found the '\n' terminators (bytes 53 / 92 / 132 …) detaching to
    // the last row.
    for byte in 0..=SEED.len() {
        if !SEED.is_char_boundary(byte) {
            continue;
        }
        assert_line_box_frames_own_row(&para, byte, "seed all-boundaries");
    }

    // Explicit spotlight on the terminator bytes the council named: these have
    // a NON-degenerate caret_rect ('\n' always shapes), so cross-check the
    // reference directly too.
    let newlines: Vec<usize> = SEED
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'\n')
        .map(|(i, _)| i)
        .collect();
    for nl in newlines {
        assert_line_box_frames_own_row(&para, nl, "seed line-terminator");
        assert_line_box_agrees_with_caret_rect(&para, nl, "seed line-terminator");
    }
}
