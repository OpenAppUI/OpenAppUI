//! [audit-2026-09/fix-wave2][X11] regression witness — the END-OF-DOCUMENT
//! caret on a line ending in TRAILING WHITESPACE must advance PAST that
//! whitespace, not stop at the last non-whitespace glyph.
//!
//! CONTEXT (A4-17 perf fix side effect): X11 made the trailing-caret
//! (`byte_offset == text.len()`) synthesis O(1) by caching it. An intermediate
//! version computed the caret x from `LineMetrics::width` (`lm.left + lm.width`)
//! — but Skia's `LineMetrics::width` EXCLUDES trailing whitespace, so the
//! end-of-document caret collapsed back to the right edge of the last
//! non-whitespace glyph. The shipped fix caches the pre-existing geometry
//! instead (the RIGHT edge of the last grapheme's `get_rects_for_range` box,
//! which DOES include the trailing-whitespace advance), so the invariants below
//! hold at O(1).
//!
//! BUG SHAPE this pins (band-aid-immune): with the `lm.width` computation, for
//! `"hello   "` (three trailing spaces) the EOF caret x is the right edge of
//! `"hello"` (== `caret_rect` at the first trailing space), so:
//!   * it does NOT advance past `caret_rect(len - 1)` (the last space's leading
//!     edge), and
//!   * a click AT the caret x maps (`hit_test_paragraph`) to the boundary after
//!     `"hello"`, NOT to `len` — the paint↔hit-test round-trip breaks.
//! Both are observed purely through the public caret / hit-test surface.
//!
//! EDGE ARMS:
//!   * `"hello   "` (3 spaces) and `"hello\t"` (a tab) — trailing whitespace of
//!     two kinds; both must advance + round-trip.
//!   * `"hello"` (NO trailing whitespace) — CONTROL: the EOF caret already sits
//!     at the visual end, so its click round-trips to `len`. Pins no-regression
//!     to the ordinary end-of-doc caret. (The trailing-`'\n'` empty-line case is
//!     pinned separately by `witness_fix61_caret_trailing_newline_line`.)
//!
//! CI-host guard: a degenerate host font collection (zero glyph advance) makes
//! every trailing space contribute nothing, so there is no advance to witness.
//! Each trailing-whitespace arm SKIPs (loudly) unless the paragraph is a single
//! line AND consecutive trailing whitespace glyphs carry a strictly positive
//! advance. This does NOT mask a real RED: with real glyphs the `lm.width`
//! collapse still produces a caret at the last non-whitespace edge.

use openapp_paint::Color;
use openapp_text::{hit_test_paragraph, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

const FONT_SIZE: f32 = 24.0;

fn layout(text: &str) -> LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    )
}

fn caret_x(para: &LaidOutParagraph, byte: usize) -> f32 {
    para.caret_rect(BytePos(byte)).origin.x
}

/// Assert the end-of-document caret on a single line ending in trailing
/// whitespace advances past that whitespace and round-trips through hit-testing.
///
/// `prefix` is the visible text; `trailing` is the trailing-whitespace run
/// (spaces / tab). The last whitespace glyph occupies `[len - 1, len)`.
fn assert_trailing_whitespace_advances(prefix: &str, trailing: &str) {
    assert!(
        !trailing.is_empty() && trailing.bytes().all(|b| b == b' ' || b == b'\t'),
        "internal: `trailing` must be a non-empty run of spaces/tabs"
    );
    let text = format!("{prefix}{trailing}");
    let para = layout(&text);
    let len = text.len();

    // CI-host guard 1: a single visual line is required for the byte→x mapping
    // below (trailing whitespace never wraps at infinite width on a real host).
    if para.line_count() != 1 {
        eprintln!(
            "skip[{text:?}]: host laid out {} visual lines (want 1); cannot witness \
             single-line trailing-whitespace advance.",
            para.line_count()
        );
        return;
    }

    // CI-host guard 2: the trailing whitespace must carry a positive advance.
    // Measure it BUG-INDEPENDENTLY from a sentinel probe `"{prefix}{trailing}."`
    // — appending a visible '.' makes the whole whitespace run INTERIOR, so its
    // advance is read from the ordinary (non-EOF) caret path, never the
    // end-of-document branch under test. (Reading it from `para` itself would
    // route through the very branch we are trying to witness, so a degenerate
    // AND a buggy host would look alike.)
    let prefix_end = prefix.len();
    let probe = layout(&format!("{text}."));
    let ws_advance = caret_x(&probe, prefix_end + trailing.len()) - caret_x(&probe, prefix_end);
    if !matches!(
        ws_advance.partial_cmp(&0.5),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!(
            "skip[{text:?}]: degenerate host — trailing whitespace carries ~zero advance \
             (measured {ws_advance:.3} from the sentinel probe); nothing to witness."
        );
        return;
    }
    let last_ws_lead = caret_x(&para, len - 1);

    // ── INVARIANT 1 (advance): the EOF caret must sit strictly RIGHT of the
    // last whitespace glyph's LEADING edge — i.e. the final trailing whitespace
    // glyph advances the caret. The `lm.width` bug puts the EOF caret back at
    // the prefix's right edge (`caret_rect(prefix_end)`), which is `>= 1` glyph
    // LEFT of `caret_rect(len - 1)`, so this fails RED.
    let eof_x = caret_x(&para, len);
    assert!(
        eof_x > last_ws_lead,
        "[{text:?}] end-of-document caret must advance PAST the last trailing \
         whitespace glyph: caret_rect({len}).x = {eof_x:.3} must be > \
         caret_rect({}).x = {last_ws_lead:.3} (the last whitespace glyph's leading \
         edge). A caret at/left of it means the trailing caret was synthesised from \
         `LineMetrics::width`, which EXCLUDES trailing whitespace.",
        len - 1
    );

    // ── INVARIANT 2 (paint↔hit-test round-trip): a click AT the EOF caret x, on
    // the line's vertical mid, must map back to `len`. With the `lm.width` bug
    // the caret sits at the prefix's right edge; a click there maps to the
    // boundary after the prefix (`prefix_end`), NOT `len` — the round-trip the
    // trailing-caret contract preserves is broken.
    let eof = para.caret_rect(BytePos(len));
    let y_mid = eof.origin.y + eof.size.height * 0.5;
    let round_trip = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::<openapp_geo::space::Local>::new(eof.origin.x, y_mid),
    );
    assert_eq!(
        round_trip, len,
        "[{text:?}] a click at the end-of-document caret x={:.3} (y={y_mid:.3}) must \
         round-trip to end-of-document byte {len}, got {round_trip}. A prefix-edge caret \
         (the `lm.width` bug) round-trips to the boundary after the visible text \
         ({prefix_end}), not {len}.",
        eof.origin.x
    );
}

#[test]
fn end_caret_advances_past_trailing_spaces() {
    assert_trailing_whitespace_advances("hello", "   ");
}

#[test]
fn end_caret_advances_past_trailing_tab() {
    assert_trailing_whitespace_advances("hello", "\t");
}

/// CONTROL (no-regression): with NO trailing whitespace the EOF caret already
/// sits at the visual end, so a click there round-trips to `len`. Proves the
/// round-trip assertion is not vacuous — it greens for the ordinary end-of-doc
/// caret and only REDs when trailing whitespace is dropped.
#[test]
fn end_caret_roundtrips_without_trailing_whitespace_control() {
    let text = "hello";
    let para = layout(text);
    if para.line_count() != 1 {
        eprintln!("skip[{text:?}]: host laid out multiple lines; control not meaningful.");
        return;
    }
    let len = text.len();
    let eof = para.caret_rect(BytePos(len));
    // Degenerate-host guard: the single line must carry width for a click at the
    // right edge to be distinguishable from the origin.
    if !matches!(
        eof.origin.x.partial_cmp(&0.5),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!(
            "skip[{text:?}]: degenerate host — EOF caret x={:.3} ~ 0; nothing to witness.",
            eof.origin.x
        );
        return;
    }
    let y_mid = eof.origin.y + eof.size.height * 0.5;
    let round_trip = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::<openapp_geo::space::Local>::new(eof.origin.x, y_mid),
    );
    assert_eq!(
        round_trip, len,
        "[{text:?}] control: the end-of-document caret x={:.3} must round-trip to byte \
         {len}, got {round_trip}.",
        eof.origin.x
    );
}
