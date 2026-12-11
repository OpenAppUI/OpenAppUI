//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ A4-17 — paragraph line accessors amortize UTF-16↔byte conversion.  ║
//! ║                                                                    ║
//! ║ `caret_rect` / `line_range` / `line_box_for_byte` convert Skia's   ║
//! ║ UTF-16 `LineMetrics` indices to bytes for EVERY line on EVERY      ║
//! ║ call. Routing each conversion through the free                     ║
//! ║ `byte_for_utf16_units` / `utf16_units_for_byte` re-scanned the     ║
//! ║ WHOLE source text per line → O(lines × bytes) per caret blink on a ║
//! ║ TextArea's single big pasted paragraph. A4-17 builds a per-        ║
//! ║ paragraph byte⇄unit map ONCE (cached; `text` is immutable) so each ║
//! ║ conversion is O(log k).                                            ║
//! ║                                                                    ║
//! ║ OBSERVABLE (not wall-clock): the `scan_probe` counter tallies      ║
//! ║ every source scalar the conversion primitives + the map builder    ║
//! ║ scan. The witness resets it, drives MANY line-accessor calls on a  ║
//! ║ many-line paragraph, and asserts the total stays bounded by a      ║
//! ║ small multiple of the TEXT LENGTH — INDEPENDENT of the call count. ║
//! ║ Pre-A4-17 (routing reverted) the count is ~calls × lines × bytes   ║
//! ║ and blows the budget; this is the AP#18 revert-replay RED.         ║
//! ║                                                                    ║
//! ║ The budget is tied to text length, NOT the call count, so it       ║
//! ║ cannot be band-aided green by shrinking the loop. DO NOT weaken.   ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named module only):
//! ```text
//! cargo nextest run -p openapp-text -E 'test(behav_a4_17_line_accessor_scan_amortized::)' --features __test-support
//! ```

#![cfg(feature = "skia")]
#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{scan_probe, BytePos, TextLayoutEngine, TextStyle};

/// A many-line ASCII paragraph: ~180 short lines separated by hard
/// newlines. ASCII is deliberate — a multibyte scalar can trip Skia's
/// wrap-truncation SYNTHETIC-geometry recovery, whose early-return path
/// bypasses the byte⇄unit conversion entirely; this witness must exercise
/// the conversion (line-metric index → byte) path. The pre-A4-17
/// O(lines × bytes) blow-up is present for ASCII too: `byte_for_utf16_units`
/// still scans `start_index` scalars per line per call.
fn many_line_paragraph() -> (openapp_text::LaidOutParagraph, String) {
    let mut text = String::new();
    for i in 0..180 {
        text.push_str("line ");
        text.push_str(&i.to_string());
        text.push_str(" some ascii content here end");
        text.push('\n');
    }
    let engine = TextLayoutEngine::new();
    let para = engine.layout(
        &text,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    (para, text)
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × perf; kind=amortization-witness; mechanism=repeated caret_rect/line_range on a many-line paragraph scan the source text a BOUNDED number of times (one map build), not once-per-line-per-call
#[test]
fn line_accessors_do_not_rescan_text_per_line_per_call() {
    let (para, text) = many_line_paragraph();
    let text_bytes = text.len();
    let line_count = para.line_count();

    // Anti-vacuity: the fixture really is a large, many-line paragraph, so
    // the O(lines × bytes) blow-up is materially different from O(bytes).
    assert!(
        line_count > 80,
        "fixture must have many lines for the amortization to matter; got {line_count}"
    );
    assert!(
        text_bytes > 2000,
        "fixture must be a large paragraph; got {text_bytes} bytes"
    );

    // Drive MANY line-accessor calls. Each pre-A4-17 call re-scanned the
    // whole text once PER LINE (the `caret_rect` line-start loop, the
    // `line_box_for_byte` containment loop, the `line_range` conversions).
    const CALLS: usize = 40;
    scan_probe::reset();
    let mut sink = 0.0f32;
    for k in 0..CALLS {
        // A byte offset that moves across the whole document.
        let off = (k * text_bytes / CALLS).min(text_bytes);
        let off = snap_down(&text, off);
        sink += para.caret_rect(BytePos(off)).origin.x;
        let _ = para.line_range(k % line_count);
        if let Some((top, _)) = para.line_box_for_byte(BytePos(off)) {
            sink += top;
        }
    }
    let scanned = scan_probe::scanned();

    // The map is built ONCE (its build scans the text a single time); every
    // subsequent conversion is an O(log k) lookup that scans NOTHING. So the
    // total scanned-scalar count is bounded by a small multiple of the text
    // length, regardless of CALLS or line_count.
    //
    // Pre-A4-17 (routing reverted, AP#18): every one of the ~CALLS calls
    // re-scans ~line_count times, so `scanned` ≈ CALLS × line_count ×
    // (avg prefix) — orders of magnitude over this budget.
    let char_count = text.chars().count() as u64;
    let budget = 3 * char_count;
    assert!(
        scanned <= budget,
        "A4-17 — line accessors must amortize the UTF-16↔byte conversion: \
         {CALLS} calls over a {line_count}-line / {text_bytes}-byte paragraph \
         scanned {scanned} scalars (budget {budget} = 3× the {char_count}-scalar \
         text). Pre-fix this is ≈ CALLS × lines × bytes."
    );
    // Anti-vacuity the other way: the map WAS built (some scan happened).
    assert!(
        scanned > 0,
        "the byte⇄unit map must actually be built (scan > 0)"
    );

    // Keep `sink` observable so the accessor calls are not optimized away.
    assert!(sink.is_finite(), "caret geometry stayed finite ({sink})");
}

/// Snap `off` down to a char boundary of `text`.
fn snap_down(text: &str, off: usize) -> usize {
    let mut o = off.min(text.len());
    while o > 0 && !text.is_char_boundary(o) {
        o -= 1;
    }
    o
}
