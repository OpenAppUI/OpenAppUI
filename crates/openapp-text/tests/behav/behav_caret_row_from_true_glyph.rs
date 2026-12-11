//! **The wrapped-CJK caret-row detachment (paint-campaign, the user's live bug).**
//!
//! In a multi-line `TextArea`, when a logical line SOFT-WRAPS into multiple
//! visual rows, the painted caret detached from the glyph it sits next to — up
//! to a full row (or, at the worst byte, a full page) away. The user saw the
//! caret on one row while backspace deleted a character that visually sat on a
//! DIFFERENT row. The DELETE was always model-correct; the defect was purely the
//! caret's displayed VISUAL ROW (its Y + which line box frames it).
//!
//! ## Root cause (two coupled defects, both on the byte→row mapping)
//!
//! The widget caret paint site + the line-aware blink-damage sliver derive the
//! caret's Y+height from [`LaidOutParagraph::line_box_for_byte`] and its X from
//! [`LaidOutParagraph::caret_rect`]. Both had a wrapped-CJK defect:
//!
//! 1. **`line_box_for_byte`** picked the caret's visual line by BYTE-RANGE
//!    containment over Skia's `LineMetrics::start_index` / `end_index`. Those
//!    indices are UNRELIABLE for soft-wrapped CJK: Skia reports overlapping,
//!    mid-scalar, and GAPPED byte ranges. For the SEED the Japanese `本` at byte
//!    132 falls in a GAP (bytes 129..135 are covered by no `line_range` — between
//!    `line_range(2)=95..129` and `line_range(3)=135..172`), so the byte-range
//!    walk fell through to a LOWER row — the line box framed a row ~2 rows below
//!    `本`'s real row.
//!
//! 2. **`caret_rect`** returned a DEGENERATE `Rect::default()` (`x=0, y=0`) for
//!    wrap-boundary bytes whose single-code-unit `get_rects_for_range([b,b+1))`
//!    came back empty (the SEED's bytes 181 / 184 at width 409). The widget takes
//!    the caret X from this rect, so those bytes' carets jumped to the LEFT
//!    MARGIN (x=0) — a full-page detachment at the worst byte.
//!
//! Meanwhile Skia's COORDINATE mapping (`get_rects_for_range` → the actual glyph
//! box) is RELIABLE. The fix derives the caret's row from the glyph's TRUE
//! rendered position, not from `LineMetrics` byte ranges.
//!
//! ## Independent ground truth
//!
//! Every assertion's reference is the byte's TRUE visual-row top read from the
//! glyph's actual rendered box via [`LaidOutParagraph::glyph_boxes_for_test`]
//! (Skia's `get_rects_for_range` for the byte's grapheme, smallest-`left` box =
//! the byte's own leading edge on its row). This is INDEPENDENT of both methods
//! under test — it consults neither `line_range` (defect 1's unreliable source)
//! nor the possibly-degenerate `caret_rect` (defect 2).
//!
//! ## Witnesses
//!
//! * `seed_line_box_top_matches_true_glyph_row` — the multi-script SEED at width
//!   409: EVERY char-boundary shaped byte's `line_box_for_byte(byte).top` frames
//!   the SAME visual row the glyph renders on (`|line_box.top - true_row_top| <
//!   TOL`, where the row top ≈ the glyph tight-top for full-height CJK).
//! * `seed_caret_rect_never_degenerate_on_shaped_byte` — EVERY shaped byte's
//!   `caret_rect` is non-degenerate (positive height) AND its y frames the true
//!   glyph row: no byte collapses the caret to the `(0,0)` corner.
//! * `wrapped_latin_line_box_top_matches_true_glyph_row` — the same strong form
//!   over a long wrapped-LATIN doc (proves the fix is not CJK-specific).
//!
//! Font-flakiness guard (mirrors the sibling wrap witnesses): geometry
//! assertions skip on a fontless host (zero-advance shaping).

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// The multi-script editor seed (mirrors `text-playground`'s `SEED_TEXTAREA`).
const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";

/// The campaign editor-well width at which the Chinese/Japanese lines soft-wrap.
const WRAP_W: f32 = 409.0;

/// A long single logical LATIN line that soft-wraps into many visual rows at a
/// narrow width (proves the fix is not specific to CJK scripts).
const LATIN: &str = "The quick brown fox jumps over the lazy dog while the industrious beaver diligently constructs an elaborate dam across the babbling brook near the ancient oak, and meanwhile several curious squirrels gather acorns for the impending winter season ahead.";

/// The tolerance in px for "the line box frames the glyph's own row". The
/// reference is the ROW TOP (the smallest glyph tight-top on the row — see
/// [`row_top_cluster`]), which the line-box `top` (`baseline - ascent`) sits at
/// or a hair above. 4px absorbs that gap + sub-pixel jitter without admitting a
/// whole-row error: a genuine row detachment is >= one row advance (~14-23px for
/// the 14px font), so it can never masquerade as within-tolerance.
const TOL: f32 = 4.0;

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

/// The glyph TIGHT-top of `byte` from its actual rendered box — INDEPENDENT of
/// `line_range` and of `caret_rect`.
///
/// Reads Skia's `get_rects_for_range` for the byte's grapheme `[byte, next)` and
/// takes the box with the SMALLEST `left` (the byte's own leading edge on its
/// row — a line-START byte's grapheme range can also surface an upstream-affinity
/// box on the previous row at a LARGER left, which we discard). Returns `None`
/// only when the grapheme produces NO box (a genuinely unshaped scalar, e.g.
/// Korean/emoji on a host without a covering fallback face) — those bytes have no
/// glyph to frame, so there is nothing to assert.
fn glyph_tight_top(para: &LaidOutParagraph, text: &str, byte: usize) -> Option<f32> {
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

/// The set of distinct visual ROW TOPS of the whole paragraph, derived purely
/// from the glyphs' rendered boxes (NOT from `line_range` / `line_box` /
/// `caret_rect`). Each row's top = the SMALLEST glyph tight-top among the glyphs
/// that render on it; glyphs whose tight-tops are within `ROW_EPS` of each other
/// are the same row.
///
/// This is the independent oracle: it clusters the reliable glyph coordinates
/// into rows without consulting any method under test.
fn row_tops(para: &LaidOutParagraph, text: &str) -> Vec<f32> {
    // Cluster glyph tight-tops; the cluster's MIN is the row top.
    const ROW_EPS: f32 = 8.0; // < min row advance (~14px); glyphs on one row
                              // share a tight-top band well under one advance.
    let mut tops: Vec<f32> = Vec::new();
    for byte in 0..text.len() {
        if !text.is_char_boundary(byte) {
            continue;
        }
        if let Some(t) = glyph_tight_top(para, text, byte) {
            match tops.iter_mut().find(|c| (**c - t).abs() < ROW_EPS) {
                Some(c) => {
                    if t < *c {
                        *c = t; // row top = smallest tight-top in the cluster
                    }
                }
                None => tops.push(t),
            }
        }
    }
    tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
    tops
}

/// The byte's TRUE visual-row TOP: the row cluster (from [`row_tops`]) whose top
/// is closest to the byte's glyph tight-top. Returns `None` for an unshaped byte.
fn true_row_top(para: &LaidOutParagraph, text: &str, byte: usize, tops: &[f32]) -> Option<f32> {
    let g = glyph_tight_top(para, text, byte)?;
    tops.iter()
        .cloned()
        .min_by(|a, b| (a - g).abs().partial_cmp(&(b - g).abs()).unwrap())
}

/// Assert `line_box_for_byte(byte).top` frames the SAME visual row the glyph at
/// `byte` renders on.
fn assert_line_box_frames_true_row(
    para: &LaidOutParagraph,
    text: &str,
    byte: usize,
    tops: &[f32],
    ctx: &str,
) {
    let Some(row_top) = true_row_top(para, text, byte, tops) else {
        return; // unshaped byte — no glyph to frame
    };
    let (box_top, _adv) = para
        .line_box_for_byte(BytePos(byte))
        .unwrap_or_else(|| panic!("{ctx}: line_box_for_byte({byte}) returned None"));
    assert!(
        (box_top - row_top).abs() < TOL,
        "{ctx}: line_box_for_byte(byte {byte}).top = {box_top:.2} is detached \
         from the glyph's TRUE visual-row top = {row_top:.2} (Δ={:.2}px >= {TOL}px \
         tolerance). The line box frames a DIFFERENT visual row than the glyph \
         renders on — the SSOT caret paints on the wrong line. Row must be derived \
         from the glyph's rendered position (get_rects_for_range), NOT from \
         LineMetrics byte-range containment (unreliable / gapped for wrapped CJK).",
        (box_top - row_top).abs(),
    );
}

/// Assert `caret_rect(byte)` is non-degenerate (positive height) AND frames the
/// glyph's true row (its y is on that row).
fn assert_caret_rect_on_true_row(
    para: &LaidOutParagraph,
    text: &str,
    byte: usize,
    tops: &[f32],
    ctx: &str,
) {
    let Some(row_top) = true_row_top(para, text, byte, tops) else {
        return; // unshaped byte
    };
    let cr = para.caret_rect(BytePos(byte));
    assert!(
        cr.size.height > 0.0,
        "{ctx}: caret_rect(byte {byte}) DEGENERATED to a zero-height box at \
         (x={:.1}, y={:.1}) — Skia emitted no single-code-unit box for this \
         wrap-boundary byte and the fallback collapsed the caret to the (0,0) \
         corner. The widget takes the caret X from this rect, so the caret jumps \
         to the left margin. The degenerate box must be recovered from the \
         grapheme box, keeping the caret on the glyph's real row (true row top \
         {row_top:.2}).",
        cr.origin.x,
        cr.origin.y,
    );
    // caret_rect.y is the glyph tight-top; it must land on the byte's TRUE row —
    // i.e. within one row of `row_top` (never a full row off). The glyph tight-top
    // sits at/below its row top by up to ~one ascent gap (<8px), so use the
    // row-clustering epsilon: a full-row detachment (>=14px) can never pass.
    const SAME_ROW: f32 = 8.0;
    assert!(
        cr.origin.y >= row_top - 1.0 && cr.origin.y < row_top + SAME_ROW,
        "{ctx}: caret_rect(byte {byte}).y = {:.2} is off the glyph's TRUE row \
         (top {row_top:.2}). The caret's Y must sit on the row the glyph renders \
         on, not a full row away.",
        cr.origin.y,
    );
}

// ---------------------------------------------------------------------------
// SEED — every shaped byte's line box frames the glyph's true visual row.
//
// Swept over several editor-well widths: the exact byte the byte-range logic
// mis-routes depends on WHERE the CJK logical lines wrap, which shifts with the
// width (on the test host, byte 132 `本` mis-routes at 200/250/300/350/450/500/
// 600 but not exactly at 409, where the Japanese line happens to wrap cleanly).
// Sweeping proves the row is derived from the glyph's TRUE position at any
// wrap-point, not just the one width where the byte-range logic is coincidentally
// right.
// ---------------------------------------------------------------------------
#[test]
fn seed_line_box_top_matches_true_glyph_row() {
    let widths = [WRAP_W, 450.0, 300.0];
    let mut asserted_any = false;
    for &w in &widths {
        let para = shape(SEED, w);
        if !host_has_real_font(&para) {
            eprintln!("skip: fontless host");
            return;
        }
        // Precondition: genuine multi-line soft-wrapping layout.
        assert!(
            para.line_count() >= 5,
            "internal: SEED at width {w} must lay out as >=5 visual rows (got {})",
            para.line_count()
        );
        let tops = row_tops(&para, SEED);
        let mut shaped = 0usize;
        for byte in 0..SEED.len() {
            if !SEED.is_char_boundary(byte) {
                continue;
            }
            if glyph_tight_top(&para, SEED, byte).is_some() {
                shaped += 1;
                let ctx = format!("SEED line_box @w={w}");
                assert_line_box_frames_true_row(&para, SEED, byte, &tops, &ctx);
            }
        }
        assert!(
            shaped >= 90,
            "internal: expected >=90 shaped SEED bytes at width {w} (got {shaped})"
        );
        asserted_any = true;
    }
    assert!(asserted_any, "internal: no width asserted");
}

// ---------------------------------------------------------------------------
// SEED — no shaped byte degenerates the caret to the (0,0) corner; every
// caret_rect frames the glyph's true row.
// ---------------------------------------------------------------------------
#[test]
fn seed_caret_rect_never_degenerate_on_shaped_byte() {
    let para = shape(SEED, WRAP_W);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let tops = row_tops(&para, SEED);
    for byte in 0..SEED.len() {
        if !SEED.is_char_boundary(byte) {
            continue;
        }
        assert_caret_rect_on_true_row(&para, SEED, byte, &tops, "SEED caret_rect");
    }
}

// ---------------------------------------------------------------------------
// Wrapped LATIN — the fix is not CJK-specific: a long single logical LATIN line
// soft-wrapped into many visual rows frames every byte on its own row.
// ---------------------------------------------------------------------------
#[test]
fn wrapped_latin_line_box_top_matches_true_glyph_row() {
    // Narrow enough that the single logical line wraps into many visual rows.
    let para = shape(LATIN, 180.0);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    assert!(
        para.line_count() >= 4,
        "internal: LATIN must soft-wrap into >=4 visual rows (got {})",
        para.line_count()
    );
    let tops = row_tops(&para, LATIN);
    for byte in 0..LATIN.len() {
        if !LATIN.is_char_boundary(byte) {
            continue;
        }
        assert_line_box_frames_true_row(&para, LATIN, byte, &tops, "LATIN line_box");
        assert_caret_rect_on_true_row(&para, LATIN, byte, &tops, "LATIN caret_rect");
    }
}
