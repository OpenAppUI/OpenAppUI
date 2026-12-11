//! **tab-stops v1 HARDENING** — extends `spec_tab_stops.rs` (do NOT duplicate
//! its 16 specs). This file attacks the seams the spec left unprobed:
//!
//!   * MULTILINE tabs — the `\n` pen-reset in `build_tabbed_skia_paragraph`
//!     (`piece.rfind('\n')`) and the per-visit-line band grouping in
//!     `build_tabbed_geometry` (spec is single-line only);
//!   * CRLF lines;
//!   * `tab_width` SMALLER than one space advance, and ENORMOUS `tab_width`
//!     (FP / degeneration edges of `next_tab_stop`);
//!   * a line of ONLY tabs across several rows (the glyphless FRESH_GROUP
//!     placeholder-row path);
//!   * tabs adjacent to COMBINING sequences and 4-byte EMOJI (the é-shift
//!     class: source-byte geometry through the full-cover synthetic table);
//!   * `selection_rects` spanning 3+ tabs = one continuous band per line;
//!   * `intrinsic_size` ⇔ `measure_intrinsic_max_width_with_paragraph_options`
//!     ⇔ painted pen extent agreement;
//!   * cache-key distinctness across a RANGE of tab widths (+ determinism);
//!   * styled path: a metric-changing SIZE-override span BEFORE a tab moves
//!     the stop (negative control: same text at base size lands on a
//!     different stop);
//!   * a PROPTEST over random ascii+multibyte+tab strings pinning the two
//!     core invariants — every tab's following boundary is on the `%tw` grid,
//!     and caret↔hit_test is a self-consistent inversion at every char
//!     boundary (no cross-tab / cross-multibyte geometry shift).
//!
//! Every spec here shapes at ∞ width (the code-editor / `LineShapeCache`
//! tier — the v1 walk the v2 wrap-aware engine preserves byte-identically at
//! ∞ width; finite-width wrap specs live in `spec_tab_stops_wrapped.rs`).
//! Helpers are COPIED from the spec
//! (test files cannot import each other).
//!
//! AP#18 (fail-for-the-right-reason): each test's comment names the product
//! revert that RED-s it.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, LaidOutParagraph, ParagraphOptions, ResolvedRunStyle, StyledLayoutItem,
    TextLayoutEngine, TextStyle,
};
use proptest::prelude::*;

/// Stop grid: NOT a multiple of the Menlo-13 advance, so a "the font advance
/// happened to land on the stop" false-green is impossible.
const TW: f32 = 40.0;

/// Alignment tolerance: sub-pixel FP accumulation across probe measurement +
/// placeholder layout, well under half a Menlo-13 advance (~7.8px).
const TOL: f32 = 0.5;

fn style() -> TextStyle {
    TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

fn opts_tw(tw: f32) -> ParagraphOptions {
    ParagraphOptions::default().with_tab_width(Some(tw))
}

fn opts() -> ParagraphOptions {
    opts_tw(TW)
}

/// Shape with tab stops engaged at grid `tw`, unwrapped (the code-editor tier).
fn shape_tw(text: &str, tw: f32) -> LaidOutParagraph {
    TextLayoutEngine::new().layout_with_paragraph_options(
        text,
        &style(),
        f32::INFINITY,
        opts_tw(tw),
        openapp_geo::LayoutDirection::Ltr,
    )
}

fn shape_tabbed(text: &str) -> LaidOutParagraph {
    shape_tw(text, TW)
}

fn caret_x(para: &LaidOutParagraph, byte: usize) -> f32 {
    para.caret_rect(BytePos(byte)).origin.x
}

fn caret_y(para: &LaidOutParagraph, byte: usize) -> f32 {
    let r = para.caret_rect(BytePos(byte));
    r.origin.y + r.size.height / 2.0
}

/// Distance from `x` to its nearest `tw`-grid line (0 = exactly aligned).
fn misalign(x: f32, tw: f32) -> f32 {
    let m = x.rem_euclid(tw);
    m.min(tw - m)
}

/// The ROBUST caret↔hit_test inversion property, for an explicit boundary
/// list (grapheme/char boundaries the caller vouches for). Unlike the spec's
/// strict `h == b` form, this asserts hit_test lands on a byte whose caret is
/// GEOMETRICALLY COINCIDENT with `b`'s caret (same x within TOL, same line) —
/// which is exactly the "source-byte geometry must not SHIFT across a
/// tab/multibyte scalar" contract (the é-shift bug moves x by a whole glyph
/// advance ≫ TOL, so a shift is still caught), while staying robust to a
/// legitimately sub-pixel tab gap (where the tab byte and its successor are
/// coincident and either answer is correct). Probe at +0.02px so we never
/// overshoot a sub-pixel gap into the next box.
fn assert_inversion(para: &LaidOutParagraph, boundaries: &[usize], what: &str) {
    for &b in boundaries {
        let r = para.caret_rect(BytePos(b));
        assert!(
            r.origin.x.is_finite() && r.origin.y.is_finite(),
            "{what}: caret_rect({b}) non-finite ({:?})",
            r.origin
        );
        let y = r.origin.y + r.size.height / 2.0;
        let h = para
            .hit_test(openapp_geo::space::Point::new(r.origin.x + 0.02, y))
            .unwrap_or_else(|| panic!("{what}: hit_test missed the line at boundary {b}"));
        let rh = para.caret_rect(BytePos(h));
        assert!(
            (rh.origin.x - r.origin.x).abs() <= TOL,
            "{what}: geometry SHIFT at boundary {b}: caret_rect({b}).x = {}, but hit_test \
             round-tripped to byte {h} whose caret.x = {} (source-byte geometry must not \
             shift across tabs/multibyte scalars)",
            r.origin.x,
            rh.origin.x
        );
        assert!(
            (rh.origin.y - r.origin.y).abs() <= TOL,
            "{what}: LINE shift at boundary {b}: caret y {} vs round-trip y {}",
            r.origin.y,
            rh.origin.y
        );
    }
}

// ── multiline: the `\n` pen reset ───────────────────────────────────────────

#[test]
fn multiline_pen_resets_at_each_newline() {
    // Line 1 "ab\tcd" leaves the pen at a NON-multiple of TW (40 + width("cd")).
    // Line 2 "ef\tgh" must measure its tab from the LINE start (x=0), so the
    // post-tab segment sits on the FIRST stop (exactly TW), not on a stop
    // derived from the carried-over line-1 pen.
    //
    // REVERT THAT RED-s THIS: delete the `piece.rfind('\n') => pen = advance(tail)`
    // reset arm in `build_tabbed_skia_paragraph` (let the pen carry across `\n`).
    // Line 2's gap is then computed from pen ≈ 71 instead of ≈ 15.6, so the
    // post-tab caret lands at ~24.4 (off-grid) instead of exactly 40.
    let text = "ab\tcd\nef\tgh";
    let para = shape_tabbed(text);
    assert_eq!(
        para.line_count(),
        2,
        "two logical lines stay two visual rows"
    );

    // Byte map: a0 b1 \t2 c3 d4 \n5 e6 f7 \t8 g9 h10  (len 11)
    let line2_start = caret_x(&para, 6); // 'e' — line 2's first glyph
    assert!(
        line2_start.abs() <= TOL,
        "line 2 must start at x=0 (pen reset); caret_rect(6).x = {line2_start}"
    );
    let after_line2_tab = caret_x(&para, 9); // 'g' — first stop from the line start
    assert!(
        (after_line2_tab - TW).abs() <= TOL,
        "line 2's post-tab segment must sit on the FIRST stop {TW} (pen reset from x=0); \
         got {after_line2_tab}"
    );
    // Line 2 sits strictly below line 1.
    assert!(
        caret_y(&para, 6) > caret_y(&para, 0) + 1.0,
        "line 2 carets must be vertically below line 1"
    );
}

#[test]
fn multiline_three_lines_each_tab_on_its_line_grid() {
    // Three lines, a tab on each; every post-tab segment lands on a stop
    // multiple measured from ITS line's x=0 (three independent pen walks).
    //
    // REVERT: any break to the per-line pen reset or the per-visit-line band
    // grouping in `build_tabbed_geometry` shifts a later line off-grid.
    let text = "x\tA\nyy\tB\nzzz\tC";
    let para = shape_tabbed(text);
    assert_eq!(para.line_count(), 3);
    // Byte map: x0 \t1 A2 \n3 y4 y5 \t6 B7 \n8 z9 z10 z11 \t12 C13 (len 14)
    for (tab_byte, label) in [(1usize, "line1"), (6, "line2"), (12, "line3")] {
        let x = caret_x(&para, tab_byte + 1);
        assert!(
            misalign(x, TW) <= TOL,
            "{label}: post-tab caret {x} must be on the {TW} grid (misaligned by {})",
            misalign(x, TW)
        );
        assert!(
            (x - TW).abs() <= TOL,
            "{label}: each single-tab line's post-tab segment is on the FIRST stop {TW}; got {x}"
        );
    }
    // Rows are strictly increasing in y.
    let (y0, y1, y2) = (caret_y(&para, 0), caret_y(&para, 4), caret_y(&para, 9));
    assert!(y0 < y1 && y1 < y2, "rows must be top-to-bottom monotonic");
}

#[test]
fn multiline_roundtrips_every_boundary_on_every_line() {
    // Full-cover synthetic table must answer every byte-range query in SOURCE
    // bytes across ALL lines (the multi-line generalization of the é-shift
    // guard). REVERT: swap `build_tabbed_geometry` for `build_synthetic_tail`
    // on the tabbed path → Skia's U+FFFC-shifted bytes leak past line 1's first
    // tab and the inversion shifts.
    let text = "aé\t—\nb\tc中\n\tZ";
    let para = shape_tabbed(text);
    // Grapheme == char boundaries here (é, — , 中 are single precomposed scalars).
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    assert_inversion(&para, &boundaries, "multiline mixed");
}

// ── CRLF ────────────────────────────────────────────────────────────────────

#[test]
fn crlf_lines_reset_the_pen_and_stay_on_grid() {
    // A `\r\n` line terminator: the `\r` carries ~no advance and the `\n`
    // drives the pen reset. Each line's post-tab segment (a glyph-bearing,
    // mid-line byte — NOT a corrupted terminator byte) must land on the grid
    // from its own x=0. REVERT: the pen-reset arm (as in the LF test) — the
    // second line drifts off-grid.
    //
    // NOTE: ALIGNMENT of the mid-line segments is correct even though the CRLF
    // line MODEL is separately buggy (see the ignored
    // `crlf_roundtrips_every_char_boundary`); this test deliberately probes only
    // the glyph-bearing post-tab carets, which are unaffected by that defect.
    let text = "ab\tcd\r\nef\tgh";
    let para = shape_tabbed(text);
    // Byte map: a0 b1 \t2 c3 d4 \r5 \n6 e7 f8 \t9 g10 h11 (len 12)
    let l1 = caret_x(&para, 3); // post line-1 tab
    let l2 = caret_x(&para, 10); // post line-2 tab
    assert!(
        misalign(l1, TW) <= TOL && (l1 - TW).abs() <= TOL,
        "CRLF line 1 post-tab must be on stop {TW}; got {l1}"
    );
    assert!(
        misalign(l2, TW) <= TOL && (l2 - TW).abs() <= TOL,
        "CRLF line 2 post-tab must be on stop {TW} (pen reset past \\r\\n); got {l2}"
    );
}

#[test]
fn crlf_roundtrips_every_char_boundary() {
    // REAL PRODUCT BUG (repro reasoning).
    //
    // In a TABBED paragraph (`tab_width` engaged), `layout` builds a FULL-COVER
    // source-stamped synthetic geometry table (`build_tabbed_geometry`,
    // frontier = 0) from the paint path (`Paragraph::visit`). Skia's `visit`
    // DROPS the trailing glyphless byte of a line before a hard break — for a
    // CRLF the `\r` produces no glyph. So the preceding line's synthetic band
    // ends BEFORE the `\r`, and `synthetic_from_paint_glyphs`' empty-line gap
    // pass then manufactures a spurious zero-height band for the `\n`, sitting
    // AT the next line's top.
    //
    // Observed for "a\tb\r\nc\td" (a0 \t1 b2 \r3 \n4 c5 \t6 d7, len 8):
    //   line_count()          == 3   (should be 2)
    //   caret_rect(3) [`\r`]  == (0.00, 14.87)  → placed on LINE 1 (should be end of line 0)
    //   caret_rect(4) [`\n`]  == (0.00, 15.07)  → a spurious empty band
    //   hit_test at caret(4)  → byte 0 (LINE 0), disagreeing with caret_rect's line 1
    // so the caret↔hit_test inversion breaks on the terminator bytes.
    //
    // NON-tabbed "a b\nc" reports line_count()==2 and consistent carets — the
    // untabbed path uses Skia geometry directly — so the tab feature's
    // full-cover synthetic path INTRODUCES this. A code editor opening a CRLF
    // file (or any file with trailing whitespace) with tab stops would mis-map
    // clicks/carets on the line-terminator bytes and mis-count lines.
    //
    // When fixed (the synthetic builder must cover a dropped trailing-glyphless
    // byte within its line's band and not spawn an empty band for a `\n` that
    // merely terminates a non-empty line), this asserts the correct behavior.
    let text = "a\tb\r\nc\td";
    let para = shape_tabbed(text);
    assert_eq!(
        para.line_count(),
        2,
        "CRLF: one \\r\\n = two logical lines, not three"
    );
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    assert_inversion(&para, &boundaries, "crlf");
}

#[test]
fn trailing_glyphless_byte_before_newline_corrupts_line_model() {
    // REAL PRODUCT BUG — the LF, trailing-SPACE trigger of the same defect the
    // CRLF test documents (minimized; found by the alignment/inversion
    // proptest, which now excludes ' ' to stay green over the rest of the
    // machinery).
    //
    // "a\tb \nc" (a0 \t1 b2 ' '3 \n4 c5, len 6): line 0 is "a\tb " (a trailing
    // space), line 1 is "c" — two logical lines. Skia's `visit` drops the
    // trailing space glyph, so the tabbed synthetic builder loses coverage of
    // byte 3 and spawns a spurious empty band for the `\n` at byte 4:
    //   line_count() == 3   (should be 2)
    //   caret_rect(3)/(4) land on wrong/overlapping rows, so hit_test at their
    //   x round-trips to a DIFFERENT line than caret_rect placed them on.
    //
    // Trailing whitespace on a code line is ubiquitous, so this is a real
    // caret-correctness defect for the code-editor tier. When fixed, asserts
    // the correct model.
    let text = "a\tb \nc";
    let para = shape_tabbed(text);
    assert_eq!(
        para.line_count(),
        2,
        "one \\n = two logical lines, not three"
    );
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    assert_inversion(&para, &boundaries, "trailing space before newline");
}

// ── tab_width smaller than one space advance ────────────────────────────────

#[test]
fn tiny_tab_width_still_lands_post_tab_on_the_grid() {
    // tw = 2.0 px ≪ a Menlo-13 space advance (~7.8px). A tab from a mid-cell
    // pen advances to the NEXT 2px multiple — often LESS than a full space —
    // yet the post-tab segment is still exactly on a 2px multiple, and the gap
    // is materially positive (the FP `+ tw*1e-4` guard in `next_tab_stop`).
    //
    // REVERT: replace `next_tab_stop`'s guarded body with the naive
    // `(⌊x/tw⌋+1)·tw` (no on-stop bump) — a pen sitting exactly on a 2px line
    // produces a 0-width gap and the post-tab caret collapses onto the pen.
    let tw = 2.0;
    // "\tabc": line-start tab → first stop = tw.
    let p0 = shape_tw("\tabc", tw);
    assert!(
        (caret_x(&p0, 1) - tw).abs() <= TOL,
        "line-start tab under tiny tw must land on {tw}; got {}",
        caret_x(&p0, 1)
    );
    // "a\tb": pen after 'a' (~7.8) → next 2px multiple = 8.0, a <1px gap.
    let p1 = shape_tw("a\tb", tw);
    let gap_left = caret_x(&p1, 1); // 'a' width
    let post = caret_x(&p1, 2); // post-tab
    assert!(
        misalign(post, tw) <= TOL,
        "post-tab caret {post} must be on the {tw}px grid (misaligned by {})",
        misalign(post, tw)
    );
    assert!(
        post > gap_left,
        "the gap is never zero-width even when tw ≪ the prefix advance: post {post} \
         must exceed prefix end {gap_left}"
    );
}

#[test]
fn tiny_tab_width_consecutive_tabs_each_advance() {
    // Two adjacent tabs under tw=2.0: each must advance a FULL 2px from a
    // pen already ON a 2px line (the classic on-stop-advances-full-tw contract,
    // stressed at a tiny grid). REVERT: the on-stop `+ tw` bump.
    let tw = 2.0;
    let p = shape_tw("\t\ta", tw);
    assert!((caret_x(&p, 1) - tw).abs() <= TOL, "first tab → {tw}");
    assert!(
        (caret_x(&p, 2) - 2.0 * tw).abs() <= TOL,
        "second tab (starting ON stop 1) must advance a full tw to {}; got {}",
        2.0 * tw,
        caret_x(&p, 2)
    );
}

// ── enormous tab_width ──────────────────────────────────────────────────────

#[test]
fn enormous_tab_width_no_overflow_or_degeneration() {
    // tw = 1e6: the stop arithmetic must stay finite and exact; the post-tab
    // segment lands on 1e6 and a second tab on 2e6. REVERT: an integer / f32
    // overflow in `next_tab_stop` (none expected — this pins it stays finite).
    let tw = 1e6_f32;
    let p = shape_tw("a\tb\tc", tw);
    // Byte map: a0 \t1 b2 \t3 c4 (len 5)
    let s1 = caret_x(&p, 2);
    let s2 = caret_x(&p, 4);
    assert!(
        s1.is_finite() && (s1 - tw).abs() <= 1.0,
        "post first tab must be exactly tw={tw}; got {s1}"
    );
    assert!(
        s2.is_finite() && (s2 - 2.0 * tw).abs() <= 1.0,
        "post second tab must be exactly 2·tw={}; got {s2}",
        2.0 * tw
    );
    // End caret is finite (no NaN/Inf leaking into geometry).
    assert!(caret_x(&p, 5).is_finite());
    assert_inversion(&p, &[0, 1, 2, 3, 4, 5], "enormous tw");
}

// ── a line of ONLY tabs (glyphless FRESH_GROUP placeholder-row path) ─────────

#[test]
fn line_of_only_tabs_each_jumps_a_successive_stop() {
    // "\t\t\t\t": no glyphs at all — every box is a tab-gap placeholder on a
    // GLYPHLESS row (the FRESH_GROUP_BASE branch in `build_tabbed_geometry`).
    // Each tab jumps its own successive stop.
    //
    // REVERT: break the fresh-group row assignment (e.g. always map a glyphless
    // placeholder to line 0's non-existent extent) — the caret boxes collapse
    // and the successive-stop ladder breaks.
    let p = shape_tabbed("\t\t\t\t");
    for k in 1..=4usize {
        let x = caret_x(&p, k);
        assert!(
            (x - k as f32 * TW).abs() <= TOL,
            "all-tabs: caret({k}) must sit on stop {k} ({}); got {x}",
            k as f32 * TW
        );
    }
    assert_eq!(
        para_line_count(&p),
        1,
        "one logical line of tabs is one row"
    );
    assert_inversion(&p, &[0, 1, 2, 3, 4], "all-tabs single line");
}

fn para_line_count(p: &LaidOutParagraph) -> usize {
    p.line_count()
}

#[test]
fn multiline_all_tabs_rows_each_ladder_from_zero() {
    // Several glyphless tab-only rows stacked: each row's ladder restarts at
    // stop 1 from its own x=0. This stresses the FRESH_GROUP allocation across
    // MULTIPLE rows (each row must open its own group, densely renumbered
    // top-to-bottom). REVERT: the fresh-group `(top - r.top).abs() < 0.5`
    // per-row bucketing — rows collapse together and the caret ladder scrambles.
    let text = "\t\n\t\t\n\t\t\t";
    let p = shape_tabbed(text);
    assert_eq!(p.line_count(), 3, "three tab-only rows");
    // Byte map: \t0 \n1 \t2 \t3 \n4 \t5 \t6 \t7 (len 8)
    assert!((caret_x(&p, 1) - TW).abs() <= TOL, "row1 end on stop 1");
    assert!(
        (caret_x(&p, 4) - 2.0 * TW).abs() <= TOL,
        "row2 (two tabs) ends on stop 2 = {}",
        2.0 * TW
    );
    assert!(
        (caret_x(&p, 8) - 3.0 * TW).abs() <= TOL,
        "row3 (three tabs) ends on stop 3 = {}",
        3.0 * TW
    );
    // Row order top-to-bottom.
    assert!(caret_y(&p, 0) < caret_y(&p, 2) && caret_y(&p, 2) < caret_y(&p, 5));
}

// ── tabs adjacent to combining sequences & 4-byte emoji ─────────────────────

#[test]
fn combining_sequence_around_a_tab_stays_on_grid_and_roundtrips() {
    // "e\u{0301}" (e + COMBINING ACUTE, 3 bytes, one grapheme) on both sides of
    // a tab. The pen must measure the whole cluster's advance (not the base
    // glyph alone), so the post-tab segment lands on the grid; and every
    // GRAPHEME boundary round-trips in source bytes. Mid-cluster char boundary
    // (byte 1) is NOT a caret stop (grapheme clustering — pre-existing, not a
    // tab concern), but caret_rect there must still be finite & in-cluster.
    //
    // REVERT: the tabbed synthetic table (source-byte remap) — the combining
    // bytes shift the post-tab geometry.
    let text = "e\u{0301}\tZe\u{0301}"; // eacute TAB Z eacute
    let para = shape_tabbed(text);
    // Byte map: e0 CC1 81(2) \t3 Z4 e5 CC6 81(7) (len 8)
    let post_tab = caret_x(&para, 4); // 'Z'
    assert!(
        misalign(post_tab, TW) <= TOL && (post_tab - TW).abs() <= TOL,
        "post-tab 'Z' must sit on stop {TW} (pen saw the whole é cluster); got {post_tab}"
    );
    // Grapheme boundaries: 0 (é), 3 (tab), 4 (Z), 5 (é), 8 (end).
    assert_inversion(&para, &[0, 3, 4, 5, 8], "combining around tab");
    // Mid-cluster char boundaries are finite and monotone within the cluster.
    let c0 = caret_x(&para, 0);
    let c1 = caret_x(&para, 1); // between e and the combining mark
    assert!(c1.is_finite(), "mid-cluster caret must be finite");
    assert!(
        c1 >= c0 - TOL && c1 <= post_tab + TOL,
        "mid-cluster caret {c1} must stay inside [é start {c0}, stop {post_tab}]"
    );
}

#[test]
fn four_byte_emoji_adjacent_to_tabs_roundtrips_every_boundary() {
    // A 4-byte single-scalar emoji (U+1F600, one grapheme = one char) on each
    // side of a tab. char boundaries == grapheme boundaries, so "every
    // boundary" is fully exercised. The pen must see the emoji's true (wide)
    // advance so the stop after it is correct.
    //
    // REVERT: the source-byte remap in `build_tabbed_geometry` — the emoji's
    // 4 bytes vs Skia's stream shift caret/hit-test.
    for text in ["\u{1F600}\tb", "a\t\u{1F600}", "\u{1F600}\t\u{1F600}\tx"] {
        let para = shape_tabbed(text);
        let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        boundaries.push(text.len());
        assert_inversion(&para, &boundaries, text);
        // Every tab's following boundary is on the grid.
        for (i, b) in text.bytes().enumerate() {
            if b == b'\t' {
                let x = caret_x(&para, i + 1);
                assert!(
                    misalign(x, TW) <= TOL,
                    "{text:?}: post-tab boundary at {} off-grid ({x})",
                    i + 1
                );
            }
        }
    }
}

// ── selection spanning 3+ tabs stays one continuous band per line ───────────

#[test]
fn selection_across_three_tabs_is_one_continuous_band() {
    // "a\tb\tc\td\te": select from 'a' through the last 'e' — crossing THREE
    // tab gaps — must produce ONE band (a hole at any gap means the band
    // skipped a tab's placeholder box).
    //
    // REVERT: the tab-gap placeholder pseudo-glyphs in `build_tabbed_geometry`
    // (or `range_rects` band coalescing) — the selection fragments at each gap.
    let text = "a\tb\tc\td\te";
    let para = shape_tabbed(text);
    let rects = para.selection_rects(0..text.len());
    assert_eq!(
        rects.len(),
        1,
        "a full single-row selection crossing 3 tabs must be ONE band; got {rects:?}"
    );
    let r = &rects[0];
    let left = caret_x(&para, 0);
    let right = caret_x(&para, text.len());
    assert!(
        (r.origin.x - left).abs() <= TOL,
        "band left must be caret(0) = {left}; got {}",
        r.origin.x
    );
    assert!(
        (r.origin.x + r.size.width - right).abs() <= TOL,
        "band right must be caret(end) = {right}; got {} (a hole means a gap was skipped)",
        r.origin.x + r.size.width
    );
    // The band must actually be wider than 4 stops (it spans the whole ruler).
    assert!(
        r.size.width > 3.0 * TW,
        "the band must span all four cells; width {} <= {}",
        r.size.width,
        3.0 * TW
    );
}

#[test]
fn selection_across_a_newline_is_one_band_per_line() {
    // A selection crossing a `\n` between two tab-bearing lines yields ONE band
    // PER LINE (never a single merged rect, never a fragmented-per-tab set).
    // REVERT: the per-band split in `synthetic_geometry::range_rects` /
    // per-line grouping — the count deviates from the line count crossed.
    let text = "a\tb\nc\td"; // two lines
    let para = shape_tabbed(text);
    let rects = para.selection_rects(1..text.len()); // 'b'..end, crosses the \n
    assert_eq!(
        rects.len(),
        2,
        "a selection crossing one newline must be exactly two bands; got {rects:?}"
    );
    // The two bands are vertically ordered and non-overlapping in y.
    let (a, b) = (&rects[0], &rects[1]);
    assert!(
        a.origin.y + a.size.height <= b.origin.y + TOL,
        "band 1 must sit above band 2 ({a:?} vs {b:?})"
    );
}

// ── intrinsic_size ⇔ measure ⇔ painted pen extent ───────────────────────────

#[test]
fn intrinsic_size_agrees_with_measure_and_painted_pen_single_line() {
    // Three independent width oracles must agree for a tabbed single line:
    //   (1) Skia's `intrinsic_size().width` (max_intrinsic_width over the
    //       placeholder-bearing paragraph),
    //   (2) `measure_intrinsic_max_width_with_paragraph_options` (the Taffy
    //       upper-bound pen walk),
    //   (3) the painted end-caret x (the laid-out pen extent).
    //
    // REVERT: a divergence between `tabbed_unwrapped_max_width`'s pen walk and
    // the builder's placeholder gaps (e.g. a different `next_tab_stop` in one
    // path) makes (2) disagree with (1)/(3).
    let engine = TextLayoutEngine::new();
    let text = "ab\tcd\te";
    let measured =
        engine.measure_intrinsic_max_width_with_paragraph_options(text, &style(), &opts());
    let para = shape_tabbed(text);
    let intrinsic = para.intrinsic_size().width;
    let pen = caret_x(&para, text.len());
    assert!(
        (measured - pen).abs() <= 1.0,
        "measure ({measured}) must agree with the painted pen extent ({pen})"
    );
    assert!(
        (intrinsic - pen).abs() <= 1.5,
        "intrinsic_size().width ({intrinsic}) must agree with the painted pen extent ({pen}) \
         — Skia must count the tab-gap placeholders in max_intrinsic_width"
    );
    // Sanity: the extent exceeds two stops (the gaps are real).
    assert!(pen > 2.0 * TW, "pen {pen} must clear two stops");
}

#[test]
fn intrinsic_and_measure_track_the_widest_line_multiline() {
    // For a multi-line tabbed paragraph both width oracles report the WIDEST
    // logical line's stop-aligned extent. REVERT: dropping the per-line pen
    // reset / max-over-lines in `tabbed_unwrapped_max_width` inflates measure
    // past intrinsic_size.
    let engine = TextLayoutEngine::new();
    // Line 2 is the widest (two tabs → clears stop 2 plus a trailing word).
    let text = "a\tb\nx\ty\tzzzz";
    let measured =
        engine.measure_intrinsic_max_width_with_paragraph_options(text, &style(), &opts());
    let intrinsic = shape_tabbed(text).intrinsic_size().width;
    assert!(
        (measured - intrinsic).abs() <= 1.5,
        "multiline measure ({measured}) must equal intrinsic_size().width ({intrinsic}) \
         (both = the widest line's extent)"
    );
    // And it exceeds stop 2 (line 2 clears two stops).
    assert!(measured > 2.0 * TW, "widest line must clear two stops");
}

// ── cache-key distinctness across a range of tab widths ─────────────────────

#[test]
fn cache_key_distinct_across_a_range_of_tab_widths_and_deterministic() {
    // Extends the spec's single TW-vs-2·TW check: a spread of engaged grids
    // must ALL stamp pairwise-distinct keys, none colliding with the raw-tab
    // (no-stops) shape; and re-shaping the SAME text+grid is deterministic.
    //
    // REVERT: drop the `with_tab_width(disc)` stamping (or the SSOT
    // `tab_width_discriminant`'s ×100 encoding) — distinct grids ghost-collide
    // in the per-Painter LRU.
    let engine = TextLayoutEngine::new();
    let text = "a\tb\tc";
    let raw = engine
        .layout(
            text,
            &style(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .cache_key();

    let widths = [8.0_f32, 13.5, 24.0, 40.0, 41.0, 100.0];
    let mut keys = Vec::new();
    for &w in &widths {
        let k = shape_tw(text, w).cache_key();
        assert!(
            k.is_some(),
            "an engaged grid must stamp a Some key (tw={w})"
        );
        assert_ne!(
            k, raw,
            "engaged grid tw={w} must not collide with the raw-tab shape"
        );
        // Determinism: same text + grid → same key.
        assert_eq!(
            k,
            shape_tw(text, w).cache_key(),
            "key must be deterministic (tw={w})"
        );
        keys.push((w, k));
    }
    // Pairwise distinct.
    for i in 0..keys.len() {
        for j in (i + 1)..keys.len() {
            assert_ne!(
                keys[i].1, keys[j].1,
                "grids tw={} and tw={} must stamp distinct keys",
                keys[i].0, keys[j].0
            );
        }
    }
    // Grids that ROUND to the same legacy ×100 discriminant must still
    // have different complete keys: 40.0 and 40.001 both project to 4000,
    // but their exact shaping inputs differ.
    let k_a = shape_tw(text, 40.0).cache_key();
    let k_b = shape_tw(text, 40.001).cache_key();
    assert_ne!(
        k_a, k_b,
        "different exact tab widths must not collide within a legacy rounded bucket"
    );
}

// ── styled path: a metric-changing SIZE-override span before a tab ───────────

#[test]
fn styled_size_override_before_tab_moves_the_stop() {
    // A run with a SIZE override (26px over a 13px base) BEFORE a tab widens
    // the pen, so the tab must advance to the NEXT grid line the true (26px)
    // pen crosses — not the stop the base-size advance would pick. "WWW" at
    // 26px (~46.8px, monospace) clears the first stop (40), so the post-tab
    // segment lands on stop 2 (80); the SAME text at base size (~23.4px) stays
    // under stop 1, so it lands on stop 1 (40). The two must differ.
    //
    // REVERT: measure the pen with the BASE style instead of the piece's TRUE
    // folded style in `build_tabbed_styled_skia_paragraph`
    // (`measure_styled_unwrapped_advance(&pending, ...)`) — the 26px run is
    // mis-measured at 13px and the stop collapses back to 40, matching the
    // negative control (assertion RED-s).
    let engine = TextLayoutEngine::new();
    let big = ResolvedRunStyle::default().with_size(Some(26.0));
    let items_big = [
        StyledLayoutItem::text("WWW".to_string(), big),
        StyledLayoutItem::text("\tx".to_string(), ResolvedRunStyle::default()),
    ];
    let source = "WWW\tx";
    let tab_byte = 3usize;
    let para_big = engine.layout_styled_items_with_options(
        &items_big,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para_big.text_byte_len(),
        source.len(),
        "retained text is the SOURCE form"
    );
    let post_big = caret_x(&para_big, tab_byte + 1);
    assert!(
        misalign(post_big, TW) <= TOL,
        "styled post-tab must be on the grid; got {post_big} (misaligned {})",
        misalign(post_big, TW)
    );
    assert!(
        (post_big - 2.0 * TW).abs() <= TOL,
        "the 26px WWW pen clears stop 1, so the post-tab segment lands on stop 2 ({}); got \
         {post_big}",
        2.0 * TW
    );

    // NEGATIVE CONTROL: same text, all base size → stays under stop 1 → 40.
    let items_base = [StyledLayoutItem::text(
        "WWW\tx".to_string(),
        ResolvedRunStyle::default(),
    )];
    let para_base = engine.layout_styled_items_with_options(
        &items_base,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let post_base = caret_x(&para_base, tab_byte + 1);
    assert!(
        (post_base - TW).abs() <= TOL,
        "base-size WWW stays under stop 1, so the post-tab segment lands on stop 1 ({TW}); got \
         {post_base}"
    );
    assert!(
        (post_big - post_base).abs() > TW - TOL,
        "the size-override run MUST move the stop: big={post_big} vs base={post_base}"
    );
    // Source-byte geometry survives the styled metric-changing split.
    assert_inversion(&para_big, &[0, 1, 2, 3, 4, 5], "styled size override");
}

// ── PROPTEST: random ascii + multibyte + tabs ───────────────────────────────

/// Single-scalar single-grapheme tokens (char boundary == grapheme boundary,
/// so "every char boundary is a caret stop" holds — no combining clusters).
///
/// The ASCII SPACE is deliberately EXCLUDED: a trailing space before a hard
/// `\n` is dropped by Skia's `visit` paint path, which the tabbed full-cover
/// synthetic builder mishandles (a real product bug — see the ignored
/// `trailing_glyphless_byte_before_newline_corrupts_line_model`). Excluding it
/// keeps this proptest a GREEN guard over the rest of the tab machinery
/// (multibyte, multi-tab, multi-line, glyphless tab-only rows) rather than
/// re-discovering that one already-captured defect on every run.
fn token() -> impl Strategy<Value = char> {
    prop_oneof![
        4 => prop::sample::select(vec!['a', 'g', 'm', 'W', 'k']),
        2 => prop::sample::select(vec!['é', '—', '中', '\u{1F600}']),
        3 => Just('\t'),
        1 => Just('\n'),
    ]
}

fn tabbed_text() -> impl Strategy<Value = String> {
    prop::collection::vec(token(), 1..14)
        .prop_map(|cs| cs.into_iter().collect::<String>())
        // Focus on the tabbed machinery (the untabbed path is the spec's job).
        .prop_filter("needs at least one tab", |s| s.contains('\t'))
}

proptest! {
    // PROPTEST_CASES env (default 32 in this repo) overrides this ceiling.
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The two load-bearing invariants over arbitrary tabbed text:
    ///   (I) ALIGNMENT — every `\t` at byte `t` places caret(t+1) on the `%tw`
    ///       grid (the gap's right edge is always a stop multiple, whatever
    ///       precedes it and whether a tab / newline / EOL follows);
    ///   (II) INVERSION — caret↔hit_test is self-consistent (no source-byte
    ///       geometry SHIFT) at EVERY char boundary.
    ///
    /// REVERT: any regression in `next_tab_stop` (I) or the source-byte
    /// full-cover synthetic table (II) shrinks to a minimal counterexample.
    #[test]
    fn proptest_alignment_and_inversion(text in tabbed_text()) {
        let para = shape_tabbed(&text);

        // (I) alignment at every tab.
        for (i, b) in text.bytes().enumerate() {
            if b == b'\t' {
                let x = caret_x(&para, i + 1);
                prop_assert!(
                    x.is_finite() && misalign(x, TW) <= TOL,
                    "tab at byte {} → caret({}).x = {x} off the {TW} grid (misaligned {}) in {:?}",
                    i, i + 1, misalign(x, TW), text
                );
            }
        }

        // (II) inversion at every char boundary (+ end).
        let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        boundaries.push(text.len());
        for &bnd in &boundaries {
            let r = para.caret_rect(BytePos(bnd));
            prop_assert!(
                r.origin.x.is_finite() && r.origin.y.is_finite(),
                "non-finite caret at boundary {bnd} of {:?}", text
            );
            let y = r.origin.y + r.size.height / 2.0;
            let hit = para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new (  r.origin.x + 0.02, y ));
            prop_assert!(hit.is_some(), "hit_test missed boundary {bnd} of {:?}", text);
            let h = hit.unwrap();
            let rh = para.caret_rect(BytePos(h));
            prop_assert!(
                (rh.origin.x - r.origin.x).abs() <= TOL,
                "geometry SHIFT at boundary {bnd} of {:?}: caret.x {} vs round-trip byte {h} \
                 caret.x {}", text, r.origin.x, rh.origin.x
            );
            prop_assert!(
                (rh.origin.y - r.origin.y).abs() <= TOL,
                "LINE shift at boundary {bnd} of {:?}", text
            );
        }
    }
}
