//! **tab-stops v2 spec — WRAP-AWARE stops.** Lifts the recorded v1 bound
//! ("stops are computed in UNWRAPPED x-space"): under a finite wrapping
//! width, a tab that lands on a soft-wrapped continuation row must align to
//! a stop measured from that ROW's own left origin, not from the logical
//! line's unwrapped start.
//!
//! Contract under test (layout.rs "tab-stops wrap-aware iteration (v2)"):
//!   * a tab on a wrapped (second/third) visual row aligns to
//!     `next_tab_stop(row_local_pen)` — the headline gate;
//!   * first-row tabs under wrapping behave identically to v1 (on row 0 the
//!     row start IS the logical start);
//!   * no-wrap parity: a finite-but-generous width (nothing wraps) produces
//!     the same glyph x-positions as `f32::INFINITY` (the short-circuit
//!     returns the v1 build untouched — CodeArea / `LineShapeCache` tier);
//!   * a gap that overflows the remaining row width wraps the tab to the
//!     next row's start and re-derives from pen ≈ 0 (one full `tw`);
//!   * the fixed-point iteration TERMINATES on adversarial narrow widths
//!     (cap-and-accept — no hang, no panic) and stays deterministic;
//!   * the styled path (`layout_styled_items_with_options`) gets the same
//!     wrapped-row alignment;
//!   * the full-cover source-byte geometry table stays coherent on wrapped
//!     tabbed rows: every boundary round-trips caret_rect → hit_test, a
//!     click after a wrapped tab lands the right byte, selections on a
//!     wrapped row cross the gap as one band;
//!   * empty-line / trailing-`\n` classification (the `c7fd94136` fix)
//!     survives wrapping.
//!
//! Helpers are COPIED from `spec_tab_stops.rs` (test files cannot import
//! each other). Widths are derived from the MEASURED Menlo advance so the
//! wrap points are host-font-robust, and the stop grid (40px) is NOT a
//! multiple of the Menlo-13 advance (~7.83px), so "the advance happened to
//! land on the stop" false-greens are impossible.
//!
//! Round-trip note: boundaries ADJACENT TO A SPACE at a soft-wrap seam are
//! skipped in the wrapped round-trip helper — a trailing space Skia's paint
//! path drops at a wrap boundary is genuinely ambiguous between the two
//! rows (pre-existing wrap semantics, not a tab behavior); tab, multibyte,
//! and newline boundaries are all still probed.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, LaidOutParagraph, ParagraphOptions, ResolvedRunStyle, StyledLayoutItem,
    TextLayoutEngine, TextStyle,
};

/// Stop grid: NOT a multiple of the Menlo-13 advance.
const TW: f32 = 40.0;

/// Alignment tolerance: sub-pixel FP accumulation across iteration
/// measurement + placeholder layout, well under half a Menlo-13 advance.
const TOL: f32 = 0.5;

fn style() -> TextStyle {
    TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

fn opts() -> ParagraphOptions {
    ParagraphOptions::default().with_tab_width(Some(TW))
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

/// Shape with tab stops engaged at a FINITE wrapping width (the v2 tier).
fn shape_wrapped(text: &str, width: f32) -> LaidOutParagraph {
    engine().layout_with_paragraph_options(
        text,
        &style(),
        width,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// The measured Menlo-13 monospace advance (host-font-robust widths).
fn adv() -> f32 {
    engine().measure_intrinsic_max_width("aaaaaaaaaa", &style()) / 10.0
}

fn caret_x(para: &LaidOutParagraph, byte: usize) -> f32 {
    para.caret_rect(BytePos(byte)).origin.x
}

fn caret_y(para: &LaidOutParagraph, byte: usize) -> f32 {
    para.caret_rect(BytePos(byte)).origin.y
}

/// Every char boundary must round-trip caret_rect → hit_test — EXCEPT
/// boundaries adjacent to a space (a dropped trailing space at a soft-wrap
/// seam is ambiguous between rows; see the module note). Tabs, multibyte
/// scalars, and newlines are all probed.
fn assert_roundtrip_boundaries(para: &LaidOutParagraph, text: &str) {
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    let bytes = text.as_bytes();
    for &b in &boundaries {
        let at_space = bytes.get(b).copied() == Some(b' ');
        let after_space = b > 0 && bytes[b - 1] == b' ';
        if at_space || after_space {
            continue;
        }
        let r = para.caret_rect(BytePos(b));
        let hit = para
            .hit_test(openapp_geo::space::Point::new(
                r.origin.x + 0.3,
                r.origin.y + r.size.height / 2.0,
            ))
            .unwrap_or_else(|| panic!("hit_test missed the line at boundary {b} of {text:?}"));
        assert_eq!(
            hit, b,
            "{text:?}: caret_rect({b}) placed x={}, y={}, but hit_test at x+0.3 returned \
             byte {hit} (wrapped-row source-byte geometry must stay coherent)",
            r.origin.x, r.origin.y
        );
    }
}

// ── (w1) HEADLINE: a tab on a wrapped row aligns to the ROW-local stop ─────

/// "aaaaaa aa\tZ" at width 7·adv wraps to rows ["aaaaaa ", "aa\tZ"]. The tab
/// sits on row 1 with a row-local pen of 2·adv (~15.7px), so Z must start at
/// the row-local stop TW=40. The v1 unwrapped pen (9·adv ≈ 70.4 → stop 80,
/// gap ≈ 9.6) would put Z at row-local ≈ 25.2 — a whole different position.
/// REVERT-RED: drop the `iterate_wrapped_tab_gaps` call in
/// `layout_with_paragraph_options` and this fails at ≈ 25.2.
#[test]
fn w1_wrapped_row_tab_aligns_to_row_local_stop() {
    let a = adv();
    let text = "aaaaaa aa\tZ";
    let para = shape_wrapped(text, 7.0 * a);
    // Z (byte 10) is on a LOWER row than the line start.
    assert!(
        caret_y(&para, 10) > caret_y(&para, 0) + 1.0,
        "\"aaaaaa aa\\tZ\" at width {} must wrap before the tab (Z on row 1); \
         y(10)={} vs y(0)={}",
        7.0 * a,
        caret_y(&para, 10),
        caret_y(&para, 0)
    );
    let x = caret_x(&para, 10);
    assert!(
        (x - TW).abs() <= TOL,
        "the segment after a WRAPPED-row tab must start at the ROW-local stop \
         {TW}; caret_rect(10).x = {x} (the v1 unwrapped pen would put it at \
         ≈ {:.1})",
        TW - (7.0 * a) % TW + 2.0 * a
    );
}

// ── (w2) first-row tabs under wrapping = v1, byte-parity with ∞ width ──────

/// "aa\tbb cc\tZ" at width 40+3·adv wraps to ["aa\tbb ", "cc\tZ"]. The FIRST
/// tab is on row 0, where the row start IS the logical start — its stop (40)
/// and every row-0 position must match the ∞-width (pure-v1) layout.
#[test]
fn w2_first_row_tab_matches_v1_and_infinity() {
    let a = adv();
    let text = "aa\tbb cc\tZ";
    let wrapped = shape_wrapped(text, TW + 3.0 * a);
    let unwrapped = shape_wrapped(text, f32::INFINITY);
    // First tab (byte 2): post-tab caret on the first stop, on row 0.
    let x3 = caret_x(&wrapped, 3);
    assert!(
        (x3 - TW).abs() <= TOL,
        "first-row tab must land on stop {TW} exactly as v1; got {x3}"
    );
    assert!(
        (caret_y(&wrapped, 3) - caret_y(&wrapped, 0)).abs() <= 0.5,
        "byte 3 must still be on row 0"
    );
    // Row-0 positions (bytes 0..=4; 5/6 are space-adjacent) match ∞ width.
    for b in 0..=4usize {
        let xw = caret_x(&wrapped, b);
        let xi = caret_x(&unwrapped, b);
        assert!(
            (xw - xi).abs() <= 0.1,
            "row-0 byte {b}: wrapped x={xw} must match the unwrapped v1 x={xi}"
        );
    }
}

// ── (w3) multiple tabs straddling the wrap: row-0 pen vs row-1 pen ─────────

/// Same text/width as w2: the SECOND tab (byte 8) is on the wrapped row with
/// a row-local pen of 2·adv, so Z lands on the row-local stop 40. Its v1
/// unwrapped pen was 40+5·adv ≈ 79 → stop 80 → gap ≈ 0.9 → Z at row-local
/// ≈ 16.6 — unmistakably wrong.
#[test]
fn w3_multiple_tabs_straddling_wrap_use_their_own_rows_pen() {
    let a = adv();
    let text = "aa\tbb cc\tZ";
    let para = shape_wrapped(text, TW + 3.0 * a);
    assert!(
        caret_y(&para, 9) > caret_y(&para, 3) + 1.0,
        "the second tab's segment must be on the wrapped row"
    );
    let x9 = caret_x(&para, 9);
    assert!(
        (x9 - TW).abs() <= TOL,
        "the tab AFTER the wrap must align to its own row's stop {TW}; got {x9}"
    );
}

// ── (w4) no-wrap parity: generous finite width ≡ ∞ width ───────────────────

/// Nothing wraps at width 400, so the no-soft-wrap short-circuit must return
/// the v1 build untouched: every caret x equals the ∞-width layout's.
/// REVERT-RED: make the iteration rebuild unconditionally (drop the
/// `tabbed_layout_has_soft_wrap` short-circuit) and any drift here fails.
#[test]
fn w4_no_wrap_finite_width_is_parity_with_infinity() {
    let text = "aa\tbb\tcc";
    let finite = shape_wrapped(text, 400.0);
    let infinite = shape_wrapped(text, f32::INFINITY);
    assert_eq!(
        finite.line_count(),
        infinite.line_count(),
        "a generous finite width must not change the row structure"
    );
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    for &b in &boundaries {
        let xf = caret_x(&finite, b);
        let xi = caret_x(&infinite, b);
        assert!(
            (xf - xi).abs() <= 0.001,
            "no-wrap parity: boundary {b} diverged (finite {xf} vs ∞ {xi}) — \
             the short-circuit must return the v1 layout byte-identically"
        );
    }
}

// ── (w5) an overflowing gap wraps the tab to the next row's start ──────────

/// "aaaaaa\tZ" at width 6·adv+2: the v1 gap (stop 80 − pen 47 ≈ 33px) cannot
/// fit after "aaaaaa" (2px remain), so Skia wraps the placeholder — the tab
/// lands at the next row's start, its row-local pen is ≈ 0, and the
/// iteration re-derives one full `tw` gap: Z at row-local 40.
#[test]
fn w5_overflowing_gap_wraps_tab_and_rederives_from_row_start() {
    let a = adv();
    let text = "aaaaaa\tZ";
    let para = shape_wrapped(text, 6.0 * a + 2.0);
    assert!(
        caret_y(&para, 7) > caret_y(&para, 0) + 1.0,
        "a gap overflowing the remaining row width must wrap the tab to the \
         next row; y(7)={} vs y(0)={}",
        caret_y(&para, 7),
        caret_y(&para, 0)
    );
    let x7 = caret_x(&para, 7);
    assert!(
        (x7 - TW).abs() <= TOL,
        "a tab at a wrapped row's start (pen ≈ 0) must open one full tw: Z at \
         {TW}; got {x7}"
    );
    assert_roundtrip_boundaries(&para, text);
}

// ── (w6) adversarial narrow width: terminates, stays full-cover ────────────

/// Many tabs at a width every gap fights with: the fixed-point iteration
/// must TERMINATE (cap-and-accept — this test returning at all is the gate)
/// with a full-cover geometry table (every boundary round-trips) and a sane
/// multi-row layout. No position is pinned — break-point churn at this width
/// is allowed to settle wherever the capped iteration lands, deterministically.
#[test]
fn w6_adversarial_narrow_width_terminates_with_full_cover_geometry() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
    let text = "aa\tbb\tcc\tdd\tee\tff";
    let para = shape_wrapped(text, 45.0);
    assert!(
        para.line_count() >= 2,
        "a 6-segment tabbed line at width 45 must wrap"
    );
    let size = para.intrinsic_size();
    assert!(
        size.width.is_finite() && size.height.is_finite() && size.height > 0.0,
        "capped layout must stay finite; got {size:?}"
    );
    assert_roundtrip_boundaries(&para, text);
}

// ── (w7) styled path: wrapped-row alignment through the styled builder ─────

/// The styled analogue of w1 — a bold run carries the wrapped tail "aa\tZ";
/// the tab on the wrapped row must align to the row-local stop with the
/// run's TRUE (bold) pen. REVERT-RED: drop the `iterate_wrapped_tab_gaps`
/// call in `layout_styled_items_tabbed`.
#[test]
fn w7_styled_wrapped_row_tab_aligns_to_row_local_stop() {
    let a = adv();
    let items = [
        StyledLayoutItem::text("aaaaaa ".to_string(), ResolvedRunStyle::default()),
        StyledLayoutItem::text(
            "aa\tZ".to_string(),
            ResolvedRunStyle::default().with_bold(true),
        ),
    ];
    let source = "aaaaaa aa\tZ";
    let para = engine().layout_styled_items_with_options(
        &items,
        &style(),
        7.0 * a,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para.text_byte_len(),
        source.len(),
        "retained text is the SOURCE form"
    );
    assert!(
        caret_y(&para, 10) > caret_y(&para, 0) + 1.0,
        "the styled tail must wrap (Z on row 1)"
    );
    let x = caret_x(&para, 10);
    assert!(
        (x - TW).abs() <= TOL,
        "styled: the segment after a WRAPPED-row tab must start at the \
         ROW-local stop {TW}; got {x}"
    );
    assert_roundtrip_boundaries(&para, source);
}

// ── (w8) styled no-wrap parity with ∞ width ────────────────────────────────

#[test]
fn w8_styled_no_wrap_finite_width_is_parity_with_infinity() {
    let items = [StyledLayoutItem::text(
        "aa\tbb\tcc".to_string(),
        ResolvedRunStyle::default(),
    )];
    let text = "aa\tbb\tcc";
    let finite = engine().layout_styled_items_with_options(
        &items,
        &style(),
        400.0,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let infinite = engine().layout_styled_items_with_options(
        &items,
        &style(),
        f32::INFINITY,
        opts(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    for &b in &boundaries {
        let xf = caret_x(&finite, b);
        let xi = caret_x(&infinite, b);
        assert!(
            (xf - xi).abs() <= 0.001,
            "styled no-wrap parity: boundary {b} diverged (finite {xf} vs ∞ {xi})"
        );
    }
}

// ── (w9) hit-testing after a wrapped tab lands the right byte ──────────────

#[test]
fn w9_hit_test_on_wrapped_tabbed_row_is_coherent() {
    let a = adv();
    let text = "aaaaaa aa\tZ";
    let para = shape_wrapped(text, 7.0 * a);
    let z_rect = para.caret_rect(BytePos(10));
    let row_y = z_rect.origin.y + z_rect.size.height / 2.0;
    // A click just right of the wrapped-row stop hits Z's byte.
    assert_eq!(
        para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            TW + 0.3,
            row_y
        )),
        Some(10),
        "a click after the wrapped tab must land the caret at Z (byte 10)"
    );
    // Half-gap rule inside the WRAPPED row's gap (row-local 2·adv .. 40):
    // left half → the tab byte, right half → past the tab.
    let gap_left = caret_x(&para, 9);
    assert!(
        gap_left < TW,
        "gap left edge (row-local prefix advance ≈ {:.1}) must sit left of \
         the stop; got {gap_left}",
        2.0 * a
    );
    let left_q = gap_left + (TW - gap_left) * 0.25;
    let right_q = gap_left + (TW - gap_left) * 0.75;
    assert_eq!(
        para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            left_q, row_y
        )),
        Some(9),
        "a hit in the wrapped gap's LEFT half must resolve to the tab byte"
    );
    assert_eq!(
        para.hit_test(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
            right_q, row_y
        )),
        Some(10),
        "a hit in the wrapped gap's RIGHT half must resolve past the tab"
    );
    assert_roundtrip_boundaries(&para, text);
}

// ── (w10) selection on a wrapped row crosses the gap as one band ───────────

#[test]
fn w10_selection_on_wrapped_row_crosses_tab_as_one_band() {
    let a = adv();
    let text = "aaaaaa aa\tZ";
    let para = shape_wrapped(text, 7.0 * a);
    // Select the whole wrapped row's content "aa\tZ" (bytes 7..11).
    let rects = para.selection_rects(7..11);
    assert_eq!(
        rects.len(),
        1,
        "a single-row selection crossing a wrapped-row tab must be ONE band; \
         got {rects:?}"
    );
    let r = &rects[0];
    let right_expect = caret_x(&para, 11);
    assert!(
        (r.origin.x + r.size.width - right_expect).abs() <= TOL,
        "band right must reach caret(11) = {right_expect}; got {} \
         (a hole means the band skipped the wrapped gap's box)",
        r.origin.x + r.size.width
    );
    assert!(
        r.origin.x <= caret_x(&para, 7) + TOL,
        "band left must start at the wrapped row's content start"
    );
}

// ── (w11) empty-line / trailing-`\n` classification survives wrapping ──────

/// The `c7fd94136` gap-`\n` classification regression witness under wrap:
/// a wrapped tabbed logical line, then an EMPTY line, then a tabbed line.
/// Rows must be ["aaaaaa ", "aa\tZ␊", "␊(empty)", "cc\td"] — the empty line
/// keeps its own band (caret + hit-test bind to byte 12) and the post-empty
/// line's first-row tab still lands on stop 40.
#[test]
fn w11_empty_line_between_wrapped_tabbed_lines_keeps_its_band() {
    let a = adv();
    let text = "aaaaaa aa\tZ\n\ncc\td";
    let para = shape_wrapped(text, 7.0 * a);
    assert_eq!(
        para.line_count(),
        4,
        "rows must be [wrap-head, wrap-tail, empty, tail-line]"
    );
    // The wrapped-row tab still row-aligns.
    assert!(
        (caret_x(&para, 10) - TW).abs() <= TOL,
        "wrapped-row stop must hold with following lines present; got {}",
        caret_x(&para, 10)
    );
    // The EMPTY line binds its own caret + hit-test (no band fabrication /
    // absorption — the classification fix).
    let r12 = para.caret_rect(BytePos(12));
    let hit = para.hit_test(openapp_geo::space::Point::new(
        r12.origin.x + 0.3,
        r12.origin.y + r12.size.height / 2.0,
    ));
    assert_eq!(
        hit,
        Some(12),
        "the empty line's byte must round-trip caret→hit"
    );
    // The line AFTER the empty line starts fresh: its tab is first-row, so
    // 'd' (byte 16) sits on stop 40.
    assert!(
        (caret_x(&para, 16) - TW).abs() <= TOL,
        "post-empty-line first-row tab must land on stop {TW}; got {}",
        caret_x(&para, 16)
    );
    assert_roundtrip_boundaries(&para, text);
}

// ── (w12) determinism: same inputs → same output ───────────────────────────

#[test]
fn w12_iterated_layout_is_deterministic() {
    let text = "aa\tbb\tcc\tdd\tee\tff";
    let p1 = shape_wrapped(text, 45.0);
    let p2 = shape_wrapped(text, 45.0);
    let mut boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    for &b in &boundaries {
        assert_eq!(
            p1.caret_rect(BytePos(b)),
            p2.caret_rect(BytePos(b)),
            "two identical shapes must produce identical geometry at byte {b}"
        );
    }
    assert_eq!(p1.line_count(), p2.line_count());
}

// ── (w13) cache key: wrapped tabbed shape keys distinctly + stably ─────────

#[test]
fn w13_wrapped_tabbed_cache_key_is_distinct_and_stable() {
    let a = adv();
    let text = "aaaaaa aa\tZ";
    let w = 7.0 * a;
    let tabbed = shape_wrapped(text, w);
    let raw = engine().layout(text, &style(), w, openapp_geo::LayoutDirection::Ltr);
    assert_ne!(
        tabbed.cache_key(),
        raw.cache_key(),
        "an engaged (iterated) tab grid must not ghost-collide with the \
         raw-tab shape at the same width"
    );
    assert_eq!(
        tabbed.cache_key(),
        shape_wrapped(text, w).cache_key(),
        "the iterated result is a pure function of (text, style, width, \
         opts) — its key must be stable"
    );
}

// ── (w14) a tab on the THIRD visual row measures from that row ─────────────

#[test]
fn w14_third_row_tab_aligns_to_its_own_rows_stop() {
    let a = adv();
    let text = "aaaaaa aaaaaa aa\tZ";
    let para = shape_wrapped(text, 7.0 * a);
    // Rows: "aaaaaa " / "aaaaaa " / "aa\tZ".
    assert!(
        caret_y(&para, 8) > caret_y(&para, 0) + 1.0,
        "row 1 must exist (first wrap)"
    );
    assert!(
        caret_y(&para, 17) > caret_y(&para, 8) + 1.0,
        "Z must sit on row 2 (second wrap)"
    );
    let x = caret_x(&para, 17);
    assert!(
        (x - TW).abs() <= TOL,
        "a THIRD-row tab must align to its own row's stop {TW}; got {x}"
    );
}
