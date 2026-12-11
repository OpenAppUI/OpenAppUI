//! Card T4 · finding **A4-17** — paragraph line accessors rescanned the whole
//! text per line for UTF-16↔byte conversion, so `caret_rect` / `line_range`
//! were O(lines × bytes) on a TextArea's single big paragraph.
//!
//! # What this pins (auditor #8 of Card T4, perf leg)
//!
//! `caret_rect`'s line-start lookup probes O(log lines) entries of the cached
//! line-start prefix table, not every line: a deterministic COUNT
//! (`LaidOutParagraph::take_caret_lines_visited`), no wall clock.
//!
//! Card `w5-67` deleted this file's two wall-clock tests
//! (`caret_rect_scales_within_budget_across_paragraph_size`, a ≤ 10× time
//! ratio for 20 vs 2 000 lines, and its equal-size control
//! `caret_rect_ratio_within_budget_for_equal_sizes_control`, which only
//! proved that ratio's teeth): the counter arm below pins the same invariant
//! exactly, on any machine, at any load.

#[allow(unused_imports)]
use crate::common;

use openapp_paint::Color;
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// A single logical text of `lines` `\n`-separated short rows.
fn many_lines(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 8);
    for i in 0..lines {
        if i > 0 {
            s.push('\n');
        }
        s.push_str("row text");
    }
    s
}

/// Number of `\n`-separated `"row text"` rows the line-start counter arm lays
/// out. At 240px width a `"row text"` row never wraps, so logical line `i`
/// starts at byte `LINE_STRIDE * i` and is a distinct VISUAL line — every
/// `i >= 1` is an entry in the paragraph's line-start prefix table.
const COUNTER_LINES: usize = 2000;
/// `"row text"` (8 bytes) + `'\n'` (1 byte).
const LINE_STRIDE: usize = 9;

/// **A4-17 auditor #8b — DETERMINISTIC counter arm (no wall clock).**
///
/// `caret_rect` at a MID-text visual-line-start byte must probe only
/// O(log lines) entries of the cached line-start prefix table — NOT rescan all
/// lines. `LaidOutParagraph::take_caret_lines_visited` reports the exact number
/// of table entries the leading-edge line-start lookup probed. The binary
/// search over ~2,000 line starts probes ≤ ~11; the pre-fix
/// `get_line_metrics().iter().any(..)` linear scan probed one per line (~2,000).
///
/// This pins the fix WITHOUT timing: an AP#18 revert of the binary search to a
/// linear scan drives the count to ~`COUNTER_LINES`, blowing the O(log) budget
/// and re-REDing this arm — machine-independent.
#[test]
fn caret_rect_line_start_lookup_is_log_lines_not_linear() {
    common::on_main(|| {
        let text = many_lines(COUNTER_LINES);
        let style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 0xFF));
        let para =
            TextLayoutEngine::new().layout(&text, &style, 240.0, openapp_geo::LayoutDirection::Ltr);

        // Guard the layout assumption: no wrapping, so line `i` starts at
        // `LINE_STRIDE * i`. If a host font wrapped `"row text"`, the byte→line
        // mapping below would be wrong — report it rather than assert vacuously.
        assert_eq!(
            para.line_count(),
            COUNTER_LINES,
            "internal: {COUNTER_LINES} unwrapped rows must be {COUNTER_LINES} \
             visual lines for the line-start byte mapping to hold; got {}",
            para.line_count()
        );

        // Start of a mid visual line (k >= 1): a genuine line-start byte that
        // takes `caret_rect`'s leading-edge affinity path through the line-start
        // lookup.
        let mid_line = COUNTER_LINES / 2;
        let mid_start = BytePos(LINE_STRIDE * mid_line);

        // Reset, issue exactly one caret query, read the probe count.
        let _ = LaidOutParagraph::take_caret_lines_visited();
        let _ = para.caret_rect(mid_start);
        let visited = LaidOutParagraph::take_caret_lines_visited();

        // The lookup MUST have run (a mid-line-start byte always reaches it);
        // a 0 here would mean the affinity path was skipped and the arm is
        // vacuous.
        assert!(
            visited >= 1,
            "[A4-17 auditor #8b] the line-start lookup must run for the mid-line \
             start byte {mid_start:?} (leading-edge affinity path); visited=0 \
             means the counter arm never exercised the lookup."
        );

        // O(log lines) budget: binary search over the ~{COUNTER_LINES} starts
        // probes ≤ ceil(log2(lines)) + 1 entries. A generous 2× margin still
        // sits two orders of magnitude below the linear-scan count.
        let log2_lines = (usize::BITS - COUNTER_LINES.leading_zeros()) as usize;
        let budget = 2 * log2_lines; // ~22 for 2,000 lines; linear would be ~2,000
        assert!(
            visited <= budget,
            "[A4-17 auditor #8b] caret_rect's line-start lookup must be \
             O(log lines): it probed {visited} of {COUNTER_LINES} line-start \
             entries (budget {budget}). The pre-fix `get_line_metrics().iter()\
             .any(..)` linear scan probes ~{COUNTER_LINES} — a binary-searched \
             prefix table probes ~{log2_lines}."
        );
    });
}
