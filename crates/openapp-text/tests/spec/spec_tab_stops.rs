//! **tab-stops v1 spec** — `\t` in laid-out text advances the pen to the
//! next multiple of `ParagraphOptions::tab_width` (logical px per stop).
//!
//! Contract under test (layout.rs "tab-stops v1 machinery"):
//!   * opt-in: `tab_width: None` (the default) is BYTE-IDENTICAL to the
//!     historical raw-U+0009 shape (probe_p413_cov_text_tab_character_advance
//!     pins that baseline; here we pin the equality itself + the finiteness
//!     SSOT rejections);
//!   * `next_stop(x) = (⌊x/tw⌋ + 1) · tw` — a tab exactly ON a stop advances
//!     a FULL `tw`, never 0;
//!   * geometry answers in SOURCE bytes (`\t` = 1 byte) from a full-cover
//!     synthetic table, so caret/hit-test/selection round-trip on every char
//!     boundary — including multibyte neighbours (the é-shift class);
//!   * both the PLAIN path (`layout_with_paragraph_options`) and the STYLED
//!     path (`layout_styled_items_with_options`, the shape_highlighted seam)
//!     honour the stops.
//!
//! Every spec here shapes at ∞ width (the code-editor case), where stops are
//! computed in UNWRAPPED x-space — the v1 walk, which the v2 wrap-aware
//! engine keeps byte-identical for the no-wrap tier. Finite-width wrap
//! interaction is specced in `spec_tab_stops_wrapped.rs`.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    finite_positive_tab_width, tab_width_discriminant, BytePos, LaidOutParagraph, ParagraphOptions,
    ResolvedRunStyle, StyledLayoutItem, TextLayoutEngine, TextStyle,
};

/// Stop grid used throughout: NOT a multiple of the Menlo-13 advance, so a
/// "the font advance happened to land on the stop" false-green is impossible.
const TW: f32 = 40.0;

/// Alignment tolerance: sub-pixel FP accumulation across probe measurement +
/// placeholder layout, well under half a Menlo-13 advance (~7.8px).
const TOL: f32 = 0.5;

fn style() -> TextStyle {
    TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

fn opts() -> ParagraphOptions {
    ParagraphOptions::default().with_tab_width(Some(TW))
}

/// Shape with tab stops engaged, unwrapped (the code-editor tier).
fn shape_tabbed(text: &str) -> LaidOutParagraph {
    TextLayoutEngine::new().layout_with_paragraph_options(
        text,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    )
}

fn caret_x(para: &LaidOutParagraph, byte: usize) -> f32 {
    para.caret_rect(BytePos(byte)).origin.x
}

/// The distance from `x` to its nearest stop-grid line (0 = exactly aligned).
fn stop_misalignment(x: f32) -> f32 {
    let m = x % TW;
    m.min(TW - m)
}

/// Every char boundary must round-trip caret_rect → hit_test (the é-shift
/// class the full-cover synthetic table exists for).
fn assert_roundtrip_all_boundaries(para: &LaidOutParagraph, text: &str) {
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    for &b in &boundaries {
        let r = para.caret_rect(BytePos(b));
        // Probe a hair right of the caret: +0.3px stays inside the LEFT half
        // of whatever box follows — including a sub-pixel tab gap (a pen
        // landing just short of a stop legitimately produces a <1px gap, and
        // a +1px probe would overshoot it entirely).
        let hit = para
            .hit_test(openapp_geo::space::Point::new(
                r.origin.x + 0.3,
                r.origin.y + r.size.height / 2.0,
            ))
            .unwrap_or_else(|| panic!("hit_test missed the line at boundary {b} of {text:?}"));
        assert_eq!(
            hit, b,
            "{text:?}: caret_rect({b}) placed x={}, but hit_test at x+0.3 returned byte {hit} \
             (source-byte geometry must not shift across tabs/multibyte scalars)",
            r.origin.x
        );
    }
}

// ── (a) tab at line start ──────────────────────────────────────────────────

#[test]
fn a_tab_at_line_start_places_first_segment_at_tw() {
    let para = shape_tabbed("\tabc");
    // Pen starts at 0; next_stop(0) = TW — the segment after the tab starts
    // exactly one full stop in.
    let x = caret_x(&para, 1);
    assert!(
        (x - TW).abs() <= TOL,
        "\"\\tabc\": the segment after a line-start tab must start at the first \
         stop {TW}; caret_rect(1).x = {x}"
    );
    // The tab's own caret (byte 0) is the gap's LEFT edge = the line start.
    let x0 = caret_x(&para, 0);
    assert!(
        x0.abs() <= TOL,
        "\"\\tabc\": caret_rect(0) must sit at the line start; got {x0}"
    );
}

// ── (b) tab exactly on a stop advances a FULL tw ───────────────────────────

#[test]
fn b_tab_exactly_on_stop_advances_full_tw_never_zero() {
    // After the first line-start tab the pen sits EXACTLY on stop 1 (TW);
    // the second tab must advance a further FULL TW — a 0-width gap here is
    // the classic ⌊x/tw⌋ off-by-one/FP bug.
    let para = shape_tabbed("\t\ta");
    let after_first = caret_x(&para, 1);
    let after_second = caret_x(&para, 2);
    assert!(
        (after_first - TW).abs() <= TOL,
        "first tab must land on stop 1 ({TW}); got {after_first}"
    );
    assert!(
        (after_second - 2.0 * TW).abs() <= TOL,
        "a tab starting EXACTLY on a stop must advance a full tw to {}; got {after_second} \
         (a zero/sub-epsilon gap means next_stop degenerated on the boundary)",
        2.0 * TW
    );
}

// ── (c) consecutive tabs each jump their own successive stop ───────────────

#[test]
fn c_consecutive_tabs_jump_successive_stops() {
    let para = shape_tabbed("a\t\tb");
    // "a" is ~7.8px, so tab 1 lands on stop 1 (TW) and tab 2 on stop 2 (2·TW).
    let after_first = caret_x(&para, 2); // byte 2 = start of the 2nd tab's gap end? No: 2 = after tab1.
    let after_second = caret_x(&para, 3); // after tab2 = start of "b".
    assert!(
        (after_first - TW).abs() <= TOL,
        "\"a\\t\\tb\": pen after the first tab must be stop 1 ({TW}); got {after_first}"
    );
    assert!(
        (after_second - 2.0 * TW).abs() <= TOL,
        "\"a\\t\\tb\": pen after the second tab must be stop 2 ({}); got {after_second}",
        2.0 * TW
    );
    assert_eq!(
        para.line_count(),
        1,
        "single logical line stays one visual row"
    );
}

// ── (d) multibyte adjacent to tabs: full round-trip ────────────────────────

#[test]
fn d_multibyte_neighbours_roundtrip_every_boundary() {
    for text in ["é\tb", "a\t—x", "aé\t—\tz"] {
        let para = shape_tabbed(text);
        assert_roundtrip_all_boundaries(&para, text);
    }
}

// ── (e) caret edges of the gap + hit-test half-gap + trailing tab ──────────

#[test]
fn e_caret_edges_and_half_gap_hit_test() {
    let text = "a\tb";
    let para = shape_tabbed(text);
    let gap_left = caret_x(&para, 1); // tab byte: gap LEFT edge = width("a")
    let gap_right = caret_x(&para, 2); // tab byte + 1: gap RIGHT edge = the stop
    assert!(
        gap_left > 0.0 && gap_left < TW,
        "gap left edge must be the prefix advance (0 < x < {TW}); got {gap_left}"
    );
    assert!(
        (gap_right - TW).abs() <= TOL,
        "gap right edge must be the stop ({TW}); got {gap_right}"
    );
    // The gap right edge IS the next segment's start (same caret, one byte).
    let b_rect = para.caret_rect(BytePos(2));
    assert!(
        (b_rect.origin.x - gap_right).abs() <= TOL,
        "caret_rect(tab+1) must equal the next segment's start"
    );
    // Half-gap hit-test: left half → tab byte, right half → tab byte + 1.
    let mid_y = b_rect.origin.y + b_rect.size.height / 2.0;
    let left_q = gap_left + (gap_right - gap_left) * 0.25;
    let right_q = gap_left + (gap_right - gap_left) * 0.75;
    assert_eq!(
        para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            left_q, mid_y
        )),
        Some(1),
        "a hit in the gap's LEFT half must resolve to the tab byte"
    );
    assert_eq!(
        para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            right_q, mid_y
        )),
        Some(2),
        "a hit in the gap's RIGHT half must resolve past the tab"
    );
}

#[test]
fn e_trailing_tab_end_caret_resolves() {
    let text = "ab\t";
    let para = shape_tabbed(text);
    let end = caret_x(&para, text.len());
    assert!(
        end.is_finite() && (end - TW).abs() <= TOL,
        "\"ab\\t\": the end-of-text caret after a trailing tab must sit on the \
         stop ({TW}); got {end}"
    );
    // Degenerate all-tabs line (glyphless row — the fresh-group path).
    let tabs_only = shape_tabbed("\t\t");
    let end2 = caret_x(&tabs_only, 2);
    assert!(
        end2.is_finite() && (end2 - 2.0 * TW).abs() <= TOL,
        "\"\\t\\t\": end caret must sit on stop 2 ({}); got {end2}",
        2.0 * TW
    );
}

// ── (f) selection across a tab: one continuous band ────────────────────────

#[test]
fn f_selection_across_tab_is_one_continuous_band() {
    let text = "ab\tcd";
    let para = shape_tabbed(text);
    // Select 'b' + tab + 'c' (bytes 1..4): one rect, spanning the gap.
    let rects = para.selection_rects(1..4);
    assert_eq!(
        rects.len(),
        1,
        "a single-row selection crossing a tab must be ONE band; got {rects:?}"
    );
    let r = &rects[0];
    let left_expect = caret_x(&para, 1);
    let right_expect = caret_x(&para, 4);
    assert!(
        (r.origin.x - left_expect).abs() <= TOL,
        "band left must be caret(1) = {left_expect}; got {}",
        r.origin.x
    );
    assert!(
        (r.origin.x + r.size.width - right_expect).abs() <= TOL,
        "band right must be caret(4) = {right_expect}; got {} \
         (a hole at the gap means the band skipped the tab's box)",
        r.origin.x + r.size.width
    );
}

// ── (g) alignment invariant: post-tab segment starts on the grid ───────────

#[test]
fn g_post_tab_segment_always_starts_on_a_stop_multiple() {
    for prefix in ["a", "ab", "abc", "abcdef", "éé", "x y", "—", "aaaaaaaaaaaa"] {
        let text = format!("{prefix}\tZ");
        let para = shape_tabbed(&text);
        let tab_byte = prefix.len();
        let x = caret_x(&para, tab_byte + 1);
        let gap_left = caret_x(&para, tab_byte);
        assert!(
            stop_misalignment(x) <= TOL,
            "{text:?}: the segment after the tab must start on a stop multiple \
             of {TW}; caret_rect({}) = {x} (misaligned by {})",
            tab_byte + 1,
            stop_misalignment(x)
        );
        assert!(
            x > gap_left,
            "{text:?}: the stop ({x}) must lie strictly right of the prefix end \
             ({gap_left}) — the gap is never zero-width"
        );
    }
}

// ── (h) None / rejected tab_width: byte-identical default behavior ─────────

/// Geometry oracle equality: same caret x at every boundary, same intrinsic
/// size, same line count — the observable surface of "byte-identical".
fn assert_same_geometry(a: &LaidOutParagraph, b: &LaidOutParagraph, text: &str, what: &str) {
    let sa = a.intrinsic_size();
    let sb = b.intrinsic_size();
    assert_eq!(sa, sb, "{what}: intrinsic_size diverged for {text:?}");
    assert_eq!(
        a.line_count(),
        b.line_count(),
        "{what}: line_count diverged"
    );
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    for &byte in &boundaries {
        let ra = a.caret_rect(BytePos(byte));
        let rb = b.caret_rect(BytePos(byte));
        assert_eq!(ra, rb, "{what}: caret_rect({byte}) diverged for {text:?}");
    }
}

#[test]
fn h_none_tab_width_is_byte_identical_to_layout() {
    let text = "a\tb";
    let engine = TextLayoutEngine::new();
    let via_layout = engine.layout(
        text,
        &style(),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let via_opts = engine.layout_with_paragraph_options(
        text,
        &style(),
        f32::INFINITY,
        ParagraphOptions::default().with_tab_width(None),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_same_geometry(&via_layout, &via_opts, text, "tab_width: None");
    assert_eq!(
        via_layout.cache_key(),
        via_opts.cache_key(),
        "tab_width: None must stamp the bit-equivalent default cache key"
    );
}

#[test]
fn h_rejected_tab_widths_behave_as_none() {
    // The finiteness SSOT rejects NaN / ±Inf / 0 / negative to "no stops":
    // the shaped geometry AND the cache key equal the default path's.
    let text = "a\tb";
    let engine = TextLayoutEngine::new();
    let baseline = engine.layout(
        text,
        &style(),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -8.0] {
        let para = engine.layout_with_paragraph_options(
            text,
            &style(),
            f32::INFINITY,
            ParagraphOptions::default().with_tab_width(Some(bad)),
            openapp_geo::LayoutDirection::Ltr,
        );
        assert_same_geometry(&baseline, &para, text, &format!("tab_width: Some({bad})"));
        assert_eq!(
            baseline.cache_key(),
            para.cache_key(),
            "a rejected tab_width ({bad}) must not stamp a discriminant"
        );
    }
}

#[test]
fn h_tabless_text_under_engaged_tab_width_is_byte_identical() {
    // No `\t` in the text ⇒ the tabbed build never engages: geometry AND
    // cache key equal the default path's (sound LRU sharing, no spurious
    // cache split — the stamping gate is "engaged", not "configured").
    let text = "no tabs here";
    let engine = TextLayoutEngine::new();
    let baseline = engine.layout(
        text,
        &style(),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let para = engine.layout_with_paragraph_options(
        text,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_same_geometry(&baseline, &para, text, "tab-less text + Some(tw)");
    assert_eq!(
        baseline.cache_key(),
        para.cache_key(),
        "a tab-less text must share the default cache slot"
    );
}

#[test]
fn h_engaged_tab_width_stamps_a_distinct_cache_key() {
    let text = "a\tb";
    let engine = TextLayoutEngine::new();
    let default_key = engine
        .layout(
            text,
            &style(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .cache_key();
    let tabbed_key = shape_tabbed(text).cache_key();
    assert_ne!(
        default_key, tabbed_key,
        "an engaged tab grid must not ghost-collide with the raw-tab shape"
    );
    let other_grid = engine
        .layout_with_paragraph_options(
            text,
            &style(),
            f32::INFINITY,
            ParagraphOptions::default().with_tab_width(Some(TW * 2.0)),
            openapp_geo::LayoutDirection::Ltr,
        )
        .cache_key();
    assert_ne!(
        tabbed_key, other_grid,
        "two different stop grids must stamp distinct cache keys"
    );
}

#[test]
fn h_finiteness_ssot_pure_contract() {
    // The SSOT itself (pure compute — the line_height precedent's shape).
    assert_eq!(finite_positive_tab_width(None), None);
    assert_eq!(finite_positive_tab_width(Some(f32::NAN)), None);
    assert_eq!(finite_positive_tab_width(Some(f32::INFINITY)), None);
    assert_eq!(finite_positive_tab_width(Some(f32::NEG_INFINITY)), None);
    assert_eq!(finite_positive_tab_width(Some(0.0)), None);
    assert_eq!(finite_positive_tab_width(Some(-1.0)), None);
    assert_eq!(finite_positive_tab_width(Some(32.0)), Some(32.0));
    // The encoder routes through the SSOT: NaN and 0.0 both encode to the
    // no-override `None`, never a shared `0` discriminant.
    assert_eq!(tab_width_discriminant(Some(f32::NAN)), None);
    assert_eq!(tab_width_discriminant(Some(0.0)), None);
    assert_eq!(tab_width_discriminant(Some(32.0)), Some(3200));
    assert_eq!(tab_width_discriminant(None), None);
}

// ── (i) styled path: span straddling a tab ─────────────────────────────────

fn bold() -> ResolvedRunStyle {
    ResolvedRunStyle::default().with_bold(true)
}

#[test]
fn i_styled_span_straddling_tab_keeps_alignment_and_band_continuity() {
    // A bold highlight run straddles the tab: "ma\tin" is ONE styled item
    // whose text contains the `\t` — the builder must split it into two
    // same-styled pieces around the stop gap. Source text: "fn ma\tin".
    let items = [
        StyledLayoutItem::text("fn ".to_string(), ResolvedRunStyle::default()),
        StyledLayoutItem::text("ma\tin".to_string(), bold()),
    ];
    let source = "fn ma\tin";
    let tab_byte = 5usize;
    let para = TextLayoutEngine::new().layout_styled_items_with_options(
        &items,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para.text_byte_len(),
        source.len(),
        "retained text is the SOURCE form"
    );
    // Alignment invariant with the TRUE (bold) pen: the post-tab piece
    // starts on a stop multiple.
    let x = caret_x(&para, tab_byte + 1);
    assert!(
        stop_misalignment(x) <= TOL,
        "styled: the segment after the tab must start on a stop multiple of \
         {TW}; caret_rect({}) = {x} (misaligned by {})",
        tab_byte + 1,
        stop_misalignment(x)
    );
    // Round-trip every boundary (source-byte geometry through the styled path).
    assert_roundtrip_all_boundaries(&para, source);
    // Selection band continuity across the tab: select "a\ti" (4..7).
    let rects = para.selection_rects(4..7);
    assert_eq!(
        rects.len(),
        1,
        "styled single-row selection crossing a tab must be ONE band; got {rects:?}"
    );
    let r = &rects[0];
    let left_expect = caret_x(&para, 4);
    let right_expect = caret_x(&para, 7);
    assert!(
        (r.origin.x - left_expect).abs() <= TOL
            && (r.origin.x + r.size.width - right_expect).abs() <= TOL,
        "styled band must span caret(4)..caret(7) = {left_expect}..{right_expect}; \
         got {}..{}",
        r.origin.x,
        r.origin.x + r.size.width
    );
}

#[test]
fn i_styled_default_options_stay_byte_identical() {
    // The old entry point is a default-forward shim: no tab stops, geometry
    // identical to the pre-tab-stops styled shape.
    let items = [StyledLayoutItem::text(
        "a\tb".to_string(),
        ResolvedRunStyle::default(),
    )];
    let engine = TextLayoutEngine::new();
    let old = engine.layout_styled_items(
        &items,
        &style(),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let via_opts = engine.layout_styled_items_with_options(
        &items,
        &style(),
        f32::INFINITY,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_same_geometry(&old, &via_opts, "a\tb", "styled default options");
}

// ── intrinsic max width agrees with the laid-out tabbed pen ────────────────

#[test]
fn tabbed_intrinsic_max_width_includes_stop_gaps() {
    let engine = TextLayoutEngine::new();
    let text = "a\tb";
    let measured =
        engine.measure_intrinsic_max_width_with_paragraph_options(text, &style(), &opts());
    // The laid-out paragraph's end caret is the true pen extent.
    let para = shape_tabbed(text);
    let end = caret_x(&para, text.len());
    assert!(
        (measured - end).abs() <= 1.0,
        "tabbed max-content ({measured}) must agree with the laid-out pen \
         extent ({end}) within rounding"
    );
    // And it exceeds the stop (the gap is included).
    assert!(
        measured > TW,
        "tabbed max-content must include the tab gap: {measured} <= {TW}"
    );
    // Default options forward to the untabbed oracle unchanged.
    let untabbed = engine.measure_intrinsic_max_width(text, &style());
    let via_default = engine.measure_intrinsic_max_width_with_paragraph_options(
        text,
        &style(),
        &ParagraphOptions::default(),
    );
    assert_eq!(
        untabbed, via_default,
        "default options must forward byte-identically"
    );
}
