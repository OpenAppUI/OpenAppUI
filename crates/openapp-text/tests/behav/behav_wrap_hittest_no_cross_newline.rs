//! BUG1 witnesses (openapp-text): a click past the end of a soft-wrapped visual
//! row must clamp to that row's CONTENT end and MUST NOT cross the hard `\n`
//! that terminates its logical line into the next logical line.
//!
//! ## Mechanism under test
//!
//! Skia's `LineMetrics::end_index` for the LAST wrapped visual row of a
//! `\n`-terminated logical line overshoots: for the campaign SEED shaped at
//! width 409 the Chinese logical line (`…那只懒狗。\n`, `\n` at byte 128) wraps
//! into two visual rows; the second row's Skia metrics report
//! `start=95, end_index=131` (and `end_excluding_whitespaces == 131`,
//! `end_including_newline == 131` — ALL three overshoot), and byte 131 is
//! INSIDE the Japanese line's first scalar `日` (bytes 129..132).
//!
//! `hit_test_paragraph` (src/hit_test.rs) returned `snap(end_index) == 129` for
//! a click past the right edge of that row — the FIRST byte of the *next*
//! logical line, past the `\n`. Pressing backspace at byte 129 then deletes the
//! `\n` and merges the Japanese line up — the user's actual complaint
//! ("I click on a portion of text, press backspace, and it deletes something on
//! another line").
//!
//! ## Witnesses
//!
//! * `W1` — a click past the right edge of the wrapped Chinese row returns a
//!   byte that is (a) a char boundary and (b) `<= 128` (the `\n` byte of that
//!   logical line): still ON the Chinese line, NOT the next line's start.
//! * `W3` — `line_range` for every visual line returns a char-boundary-safe
//!   `[start, end)` that never crosses a `\n` mid-scalar. (At HEAD `line_range(2)`
//!   returned `95..131`, `end == 131` interior to `日`.)
//! * Control (GREEN guard) — a MID-row click on the Chinese wrap row resolves to
//!   a byte strictly inside the Chinese line (NOT clamped), proving the fix only
//!   touches the past-the-end clamp, not the in-band path.
//!
//! Font-flakiness guard mirrors `cov_hit_test_clamp_fallbacks.rs`: geometry
//! assertions skip on a fontless host (zero-advance shaping); the char-boundary
//! + no-cross-newline invariants are properties of the clamp logic and always
//! run once real wrapping is present.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{hit_test_paragraph, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// The multi-script editor seed (mirrors `text-playground`'s `SEED_TEXTAREA`).
const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";

/// Wrap width at which the Chinese logical line soft-wraps into two rows (the
/// real editor well width the campaign reproduced against).
const WRAP_W: f32 = 409.0;

/// Byte offset of the `\n` that terminates the Chinese logical line.
const CHINESE_NEWLINE: usize = 128;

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

/// The visual line whose byte range contains `byte` as an interior/start
/// offset (the last visual row of the Chinese logical line). Returns its index.
fn last_chinese_wrap_row(para: &LaidOutParagraph) -> Option<usize> {
    // The Chinese logical line is bytes 54..=128 (`\n` at 128). Its last wrapped
    // row is the visual line whose range starts after 54 but before 128.
    for l in 0..para.line_count() {
        let r = para.line_range(l);
        if r.start > 54 && r.start < CHINESE_NEWLINE {
            return Some(l);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// W1 — click past the wrapped Chinese row must not cross the '\n'.
// ---------------------------------------------------------------------------
#[test]
fn w1_click_past_wrapped_row_stays_on_its_logical_line() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host, no wrapping geometry");
        return;
    }
    // Precondition: the Chinese line actually wrapped (>5 visual lines for 5
    // logical lines). If the host font shaped it onto one row, the bug's
    // preconditions are absent — skip rather than assert vacuously.
    let Some(row) = last_chinese_wrap_row(&para) else {
        eprintln!("skip: Chinese line did not soft-wrap on this host font");
        return;
    };

    // A y squarely inside that wrap row's vertical band, from its own caret.
    let row_start = para.line_range(row).start;
    let cr = para.caret_rect(BytePos(row_start));
    let y = cr.origin.y + cr.size.height / 2.0;

    // Click FAR past the right edge of the well.
    let off = hit_test_paragraph(&para, openapp_geo::space::Point::new(10_000.0, y));

    assert!(
        SEED.is_char_boundary(off),
        "W1: past-end clamp returned byte {off}, not a char boundary"
    );
    assert!(
        off <= CHINESE_NEWLINE,
        "W1 (the user's bug): clicking past the end of the wrapped Chinese row \
         resolved to byte {off}, which is AT OR PAST the '\\n' at byte \
         {CHINESE_NEWLINE} — it crossed into the next logical line. Backspace \
         there deletes the newline and merges the Japanese line up. The clamp \
         must stay on the Chinese line (byte <= {CHINESE_NEWLINE})."
    );
    // And it must be at/after the row's own start (a real position on the row).
    assert!(
        off >= row_start,
        "W1: clamp {off} landed before the wrap row's start {row_start}"
    );
}

// ---------------------------------------------------------------------------
// W1b — backspace-at-caret semantics: the byte just before the resolved caret
// must be a CONTENT char of the Chinese line (e.g. '。'), never the '\n'.
// ---------------------------------------------------------------------------
#[test]
fn w1b_backspace_target_is_content_not_newline() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let Some(row) = last_chinese_wrap_row(&para) else {
        eprintln!("skip: no soft wrap on this host font");
        return;
    };
    let row_start = para.line_range(row).start;
    let cr = para.caret_rect(BytePos(row_start));
    let y = cr.origin.y + cr.size.height / 2.0;
    let off = hit_test_paragraph(&para, openapp_geo::space::Point::new(10_000.0, y));

    // A backspace deletes the scalar ending at `off`. Find its start.
    assert!(off > 0, "W1b: caret at 0 has nothing to backspace");
    let mut prev = off - 1;
    while prev > 0 && !SEED.is_char_boundary(prev) {
        prev -= 1;
    }
    let deleted = &SEED[prev..off];
    assert_ne!(
        deleted, "\n",
        "W1b: backspace at the resolved caret would delete the '\\n' (merging \
         lines). Resolved caret byte = {off}; deleted scalar = {deleted:?}. It \
         must delete a VISIBLE char of the Chinese row instead."
    );
}

// ---------------------------------------------------------------------------
// W3 — every visual line's line_range is char-boundary-safe and never crosses
// a '\n' mid-scalar.
// ---------------------------------------------------------------------------
#[test]
fn w3_line_range_is_char_boundary_safe_and_no_cross_newline() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    if last_chinese_wrap_row(&para).is_none() {
        eprintln!("skip: no soft wrap on this host font");
        return;
    }

    let newlines: Vec<usize> = SEED
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'\n')
        .map(|(i, _)| i)
        .collect();

    for l in 0..para.line_count() {
        let r = para.line_range(l);
        assert!(
            SEED.is_char_boundary(r.start),
            "W3: line_range({l}).start = {} is not a char boundary",
            r.start
        );
        assert!(
            SEED.is_char_boundary(r.end),
            "W3: line_range({l}).end = {} is not a char boundary (it splits a \
             multibyte scalar — Skia's end_index overshot the '\\n' into the \
             next logical line's first char)",
            r.end
        );
        assert!(r.start <= r.end, "W3: line_range({l}) = {r:?} is inverted");
        // A visual row must not span ACROSS a hard '\n' that is strictly inside
        // (start, end): the '\n' delimits logical lines, so no single visual row
        // may contain content from two logical lines.
        for &nl in &newlines {
            assert!(
                !(r.start < nl && nl < r.end.saturating_sub(0) && r.end > nl + 1),
                "W3: line_range({l}) = {r:?} spans across the '\\n' at byte {nl} \
                 — a visual row crossed a logical-line boundary"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// W1c — affinity coherence: `caret_rect` for the FIRST byte of a logical line
// that follows a soft-wrapped predecessor must paint on THAT line's row, not a
// row UP. At HEAD `caret_rect(129)` (Japanese line start after the wrapped
// Chinese line) painted at y=34.98 (the Chinese row) while a click at the
// Japanese row's left `hit_test`s to byte 129 — paint and click disagreed by a
// full line. This asserts paint<->click coherence: the byte a click on a row
// resolves to must paint back onto that same row.
// ---------------------------------------------------------------------------
#[test]
fn w1c_line_start_after_wrap_paints_on_its_own_row() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    if last_chinese_wrap_row(&para).is_none() {
        eprintln!("skip: no soft wrap on this host font");
        return;
    }

    // The Japanese logical line begins at byte 129 — the `\n`+1 boundary
    // immediately after the wrapped Chinese line's terminating `\n` at 128.
    // This is the affinity byte: it is simultaneously the trailing edge of the
    // Chinese wrapped content and the LEADING edge of the Japanese row.
    const JP_START: usize = 129; // start of `日`
    assert!(
        SEED.is_char_boundary(JP_START),
        "internal: byte {JP_START} must be a char boundary (start of 日)"
    );

    // The Chinese wrapped content sits above the Japanese line. Establish a
    // reference row y from a byte KNOWN to be on the Chinese line (its '。' at
    // byte 125), and a reference for the TRUE Japanese row from the SECOND char
    // of the Japanese line (byte 132 = '本'), whose per-code-unit box Skia
    // positions correctly (only the line-START byte 129 hits the affinity bug).
    let chinese_y = para.caret_rect(BytePos(125)).origin.y; // on the Chinese row
    let jp_true_y = para.caret_rect(BytePos(132)).origin.y; // true Japanese row
                                                            // Precondition: the Japanese row is genuinely below the Chinese row.
    assert!(
        jp_true_y > chinese_y + 1.0,
        "internal: the Japanese row (y={jp_true_y:.2}) must sit below the \
         Chinese row (y={chinese_y:.2}) for this witness to be meaningful"
    );

    // THE AFFINITY ASSERTION. The caret for the Japanese-line-START byte (129)
    // must paint on the JAPANESE row, i.e. at (close to) `jp_true_y`, NOT a full
    // line up on the Chinese row. At HEAD Skia's upstream-affinity per-code-unit
    // box placed it at the Chinese row's y (34.98) — a full line above its own
    // row — so a click at the Japanese row's left (which correctly hit_tests to
    // byte 129) painted the caret one line up: paint<->click incoherence.
    let jp_caret_y = para.caret_rect(BytePos(JP_START)).origin.y;
    let jp_caret_h = para.caret_rect(BytePos(JP_START)).size.height.max(1.0);
    assert!(
        (jp_caret_y - jp_true_y).abs() < jp_caret_h,
        "W1c (affinity): caret_rect(byte {JP_START}) — the Japanese line START \
         after the wrapped Chinese line — paints at y={jp_caret_y:.2}, not on \
         its own row (y={jp_true_y:.2}, Chinese row y={chinese_y:.2}). Skia's \
         upstream-affinity box placed the line-start caret on the PREVIOUS \
         wrapped row; a click at the Japanese row's left maps to this byte, so \
         paint and click disagreed by a full line."
    );

    // Paint<->click coherence, end to end: click at the LEFT of the Japanese
    // row's band and confirm the resolved byte's caret paints on that same row.
    let clicked = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::new(-50.0, jp_true_y + jp_caret_h / 2.0),
    );
    let clicked_y = para.caret_rect(BytePos(clicked)).origin.y;
    assert!(
        (clicked_y - jp_true_y).abs() < jp_caret_h,
        "W1c (paint<->click): a click at the Japanese row's left resolved to \
         byte {clicked} whose caret paints at y={clicked_y:.2}, off the row it \
         was clicked on (y={jp_true_y:.2}). Paint and click must agree."
    );
}

// ---------------------------------------------------------------------------
// CONTROL (GREEN guard) — a mid-row click resolves INSIDE the Chinese line, so
// the fix does not disturb the in-band hit path.
// ---------------------------------------------------------------------------
#[test]
fn control_mid_row_click_stays_inside_chinese_line() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let Some(row) = last_chinese_wrap_row(&para) else {
        eprintln!("skip: no soft wrap on this host font");
        return;
    };
    let row_start = para.line_range(row).start;
    let cr = para.caret_rect(BytePos(row_start));
    let y = cr.origin.y + cr.size.height / 2.0;
    // A modest x well within the row (not past the end).
    let off = hit_test_paragraph(&para, openapp_geo::space::Point::new(40.0, y));
    assert!(SEED.is_char_boundary(off), "control: {off} not a boundary");
    assert!(
        (54..=CHINESE_NEWLINE).contains(&off),
        "control: a mid-row click must land inside the Chinese logical line \
         (54..={CHINESE_NEWLINE}); got {off}"
    );
}
