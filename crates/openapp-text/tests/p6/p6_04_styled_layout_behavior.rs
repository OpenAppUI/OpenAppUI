//! p6-04 behavioral witness — N-run styled Skia shaping + the inline-block
//! placeholder seam.
//!
//! This is the SINGLE behavioral gate the p6-04 card OWNS
//! (`docs/build/phase6-RichText/p6-04-styled-layout.md` §"Acceptance gate";
//! INDEX BEHAVIORAL registry row p6-04). There is NO pre-landed source-presence
//! witness for this card — its production surface is a set of
//! `#[doc(hidden)] pub` styled-layout extensions
//! (`TextLayoutEngine::layout_styled` / `layout_styled_items` +
//! `LaidOutParagraph::placeholder_rects`), not a new *documented* public symbol
//! the `spec_red` idiom can pin. So this file is authored AT EXECUTION (a
//! behavioral RED cannot pre-compile against the absent `layout_styled` API)
//! and it DRIVES THE REAL PRODUCTION PATH, asserting genuine Skia-reported
//! rect geometry — never a return value, trace, or `NextWake` proxy (AP#15).
//!
//! # The band-aid-immune observables
//!
//! Each assertion reads Skia's OWN post-layout rect geometry
//! (`selection_rects` over a run's byte range = the run's shaped advance;
//! `placeholder_rects` = the reserved inline-block rect). These reflect ONLY
//! what was actually `push_style` / `add_text` / `add_placeholder`'d into the
//! builder — there is no count, flag, or return value to spoof; the glyphs were
//! either shaped per-run or they were not, and the rect widths report the
//! truth.
//!
//! 1. **Per-run shaping** — a 3-run same-glyph-count line (`AAAA` plain / bold
//!    / italic) produces DISTINCT shaped-run widths
//!    (`width(bold) != width(plain)` AND `width(italic) != width(plain)`,
//!    strict `> EPS`). A band-aid that shapes the whole string in one style
//!    yields three EQUAL widths → RED.
//! 2. **Style-bleed / per-run-isolation guard** — the plain run that FOLLOWS
//!    the bold run shapes at the plain width (≈ a reference plain run), NOT the
//!    bold width. This pins that each run is shaped against its OWN style, not a
//!    bled-forward neighbor. (Note: the production loop pushes each run's FULL
//!    folded style, so a following run never *inherits* a neighbor's style — a
//!    missing `builder.pop()` is therefore defensive, not bleed-causing, in
//!    this shape; the genuine band-aid this assertion catches is any collapse
//!    to a shared style, see the AP#18 note below. It WOULD catch a future
//!    delta-push-without-pop refactor.)
//! 3. **Font-inheritance guard** (D9) — a 1-run default-`RichStyle` styled
//!    paragraph is rect-byte-identical (within EPS) to the single-style
//!    `TextLayoutEngine::layout` over the same text + base. Proves the styled
//!    path does not drift font family / size and protects the Latin
//!    single-style goldens.
//! 4. **Placeholder seam** — one inline-block item of known `Size{w,h}` yields
//!    EXACTLY one `placeholder_rects()` rect with `width ≈ w` / `height ≈ h`
//!    that the surrounding text rects do NOT (horizontally) overlap — the line
//!    box flowed the text around the reserved block. Drop the placeholder and
//!    `placeholder_rects()` is empty → RED.
//!
//! # Font choice (maker note — why `Helvetica Neue`, not the bare system font)
//!
//! D9 fixes font family + size from the widget base, so the per-run distinct-
//! width observable depends on the base font's bold + italic FACES having
//! distinct glyph advances. The bare macOS system UI font (`FontMgr::new()`
//! default) synthesizes its italic by SKEW — the italic advance equals the
//! upright advance, so an advance-based `italic != plain` assertion on it would
//! false-fail a CORRECT implementation. `Helvetica Neue` is a core macOS system
//! font (guaranteed present on this macOS-first framework's only target) with
//! genuine bold AND italic faces whose `'A'` advances are deterministically
//! distinct from the regular face. The witness pins it as the base family and
//! verifies it resolved (non-zero advance). This preserves the card's exact
//! plain/bold/italic 3-run distinct-width intent while staying robust.
//!
//! # Band-aid immunity (AP#18 revert-replay) — the witness banner
//!
//! Reverting the per-run loop in `build_styled_skia_paragraph` back to a single
//! `push_style` / `add_text` over the whole concatenated text (the pre-p6-04
//! single-style shape) MUST re-RED this witness: the three runs collapse to one
//! uniform width (fails #1 — per-run-distinct — AND #2 — style isolation, the
//! trailing plain run then equals bold) and the placeholder is never reserved
//! (fails #4 — `placeholder_rects()` empty). VERIFIED at execution: that exact
//! single-style collapse re-REDs #1, #2, and #4. Setting font family/size from
//! a `RichStyle` (violating D9) re-REDs #3 (the 1-run path would drift from the
//! single-style layout).
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken / invert any
//! assertion to pass — green it only by genuine per-run shaping.
//!
//! # Registry
//! docs/build/phase6-RichText/INDEX.md (BEHAVIORAL registry, p6-04 row)

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::Color;
use openapp_text::{
    BytePos, RichStyle, StyledLayoutItem, StyledString, StyledTextModel, TextLayoutEngine,
    TextModel, TextStyle,
};

/// Sub-pixel-robust comparison margin (logical pixels). Bold/plain and
/// italic/plain advances on the pinned font differ by more than this; we use it
/// to make every inequality strict and every equality tolerant of Skia's
/// sub-pixel rounding.
const EPS: f32 = 0.5;

/// A core macOS system font with genuine bold + italic faces (see the module
/// `# Font choice` note). Pinned as the base family so the per-run distinct-
/// width observable is deterministic.
const BASE_FAMILY: &str = "Helvetica Neue";

/// The base widget style every run inherits family + size from (D9), pinned to
/// [`BASE_FAMILY`] at a concrete 24px size so the shaped advances are
/// unambiguously non-zero and the bold / italic faces are distinct.
fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn plain_style() -> RichStyle {
    RichStyle::default()
}

fn bold_style() -> RichStyle {
    RichStyle::default().with_bold(true)
}

fn italic_style() -> RichStyle {
    RichStyle::default().with_italic(true)
}

/// The shaped advance (logical-pixel width) of the byte range `start..end` in a
/// laid-out paragraph, read back through the SHIPPED `selection_rects` query
/// (which forwards to Skia's `get_rects_for_range(.., Tight, Tight)`). For a
/// single visual line this is one rect whose width is the run's true shaped
/// advance — the band-aid-immune geometry observable.
fn run_width(para: &openapp_text::LaidOutParagraph, start: usize, end: usize) -> f32 {
    let rects = para.selection_rects(start..end);
    assert!(
        !rects.is_empty(),
        "selection_rects({start}..{end}) returned no rect — the run did not shape \
         (a styled run must produce a tight rect)"
    );
    // Single visual line (we lay out at f32::INFINITY): sum the rect widths in
    // case Skia splits a run across boxes; here it is one box.
    rects.iter().map(|r| r.size.width).sum()
}

/// Build a fresh engine over Skia's default platform font manager (it resolves
/// the pinned [`BASE_FAMILY`] on this macOS host).
fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

/// A styled `AAAA|AAAA|AAAA` document: run 0 plain, run 1 bold, run 2 italic.
/// Each run is the SAME glyph count (4× 'A', 1 byte each), so any width
/// difference is attributable to STYLE, not text length.
fn three_run_model() -> StyledString {
    let mut m = StyledString::with_text("AAAAAAAAAAAA", plain_style());
    m.set_style(BytePos(4)..BytePos(8), bold_style());
    m.set_style(BytePos(8)..BytePos(12), italic_style());
    m
}

#[test]
fn per_run_shaping_produces_distinct_widths() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
    let eng = engine();
    let base = base_style();
    let model = three_run_model();

    // Sanity: the model actually partitioned into three distinct-style runs
    // (so the test is exercising N-run shaping, not a coalesced single run).
    let run_count = model
        .runs_in(BytePos(0)..model.len())
        .collect::<Vec<_>>()
        .len();
    assert_eq!(
        run_count, 3,
        "the 3-run fixture must present three runs to the shaper; got {run_count}"
    );

    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let w_plain = run_width(&para, 0, 4);
    let w_bold = run_width(&para, 4, 8);
    let w_italic = run_width(&para, 8, 12);

    // Precondition: the pinned base family resolved (non-zero advance). If
    // shaping fell back to a zero-advance glyph the whole observable is void.
    assert!(
        w_plain > EPS,
        "the plain run must shape with non-zero advance (did `{BASE_FAMILY}` \
         resolve?); got {w_plain}"
    );

    // Bold differs from plain (heavier glyph advances) — and on this font it is
    // strictly wider.
    assert!(
        (w_bold - w_plain).abs() > EPS,
        "bold run ({w_bold}) must shape with a DIFFERENT advance than the plain \
         run ({w_plain}) by > {EPS}px — equal widths mean the whole line shaped \
         in one style (missing per-run push_style)"
    );
    assert!(
        w_bold > w_plain,
        "bold run ({w_bold}) is expected to be wider than plain ({w_plain})"
    );

    // Italic differs from plain — the true italic face on `Helvetica Neue` has
    // distinct `'A'` metrics from the regular face (a synthetic-skew italic
    // would tie plain; the pinned font has a real italic face).
    assert!(
        (w_italic - w_plain).abs() > EPS,
        "italic run ({w_italic}) must shape with a DIFFERENT advance than the \
         plain run ({w_plain}) by > {EPS}px — equal widths mean italic was not \
         applied per-run"
    );
}

#[test]
fn style_bleed_guard_trailing_plain_run_is_not_bold() {
    let eng = engine();
    let base = base_style();

    // 4 runs: plain | bold | plain (FOLLOWS bold) | italic. The third run is
    // plain again; if `pop()` is omitted after the bold run, run 2 inherits
    // bold and shapes WIDE.
    let mut model = StyledString::with_text("AAAAAAAAAAAAAAAA", plain_style());
    model.set_style(BytePos(4)..BytePos(8), bold_style());
    // run 2 (8..12) stays plain (default); run 3 (12..16) italic.
    model.set_style(BytePos(12)..BytePos(16), italic_style());

    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let w_plain_first = run_width(&para, 0, 4); // reference plain (run 0)
    let w_bold = run_width(&para, 4, 8);
    let w_plain_after_bold = run_width(&para, 8, 12); // the bleed-sensitive run

    // The trailing plain run must shape at the plain width, NOT the bold width.
    assert!(
        (w_plain_after_bold - w_plain_first).abs() < EPS,
        "the plain run FOLLOWING the bold run ({w_plain_after_bold}) must shape \
         at the reference plain width ({w_plain_first}) — a missing builder.pop() \
         would bleed the bold style forward and widen it toward the bold width \
         ({w_bold})"
    );
    // And it must be measurably narrower than the bold run (the bleed would
    // make it ≈ bold).
    assert!(
        w_plain_after_bold + EPS < w_bold,
        "the trailing plain run ({w_plain_after_bold}) must be narrower than the \
         bold run ({w_bold}); if it equals bold, the bold style bled past pop()"
    );
}

#[test]
fn font_inheritance_one_run_default_matches_single_style_layout() {
    let eng = engine();
    let base = base_style();
    let text = "Hamburgefonstiv"; // a varied-advance Latin string

    // Single-style path (the byte-unchanged v0.1 layout).
    let single = eng.layout(
        text,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // 1-run default-RichStyle styled paragraph over the SAME text + base.
    let model = StyledString::with_text(text, plain_style());
    let styled = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Walk the string char-boundary by char-boundary and assert the styled
    // path's per-position rects are byte-identical (within EPS) to the
    // single-style path — proving the styled fold does not drift family / size
    // (D9) and the Latin single-style goldens are safe.
    let mut idx = 0usize;
    while idx < text.len() {
        let mut next = idx + 1;
        while next < text.len() && !text.is_char_boundary(next) {
            next += 1;
        }
        let s_single = single.selection_rects(idx..next);
        let s_styled = styled.selection_rects(idx..next);
        assert_eq!(
            s_single.len(),
            s_styled.len(),
            "styled vs single-style rect COUNT differs at {idx}..{next}"
        );
        for (a, b) in s_single.iter().zip(s_styled.iter()) {
            assert!(
                (a.origin.x - b.origin.x).abs() < EPS
                    && (a.origin.y - b.origin.y).abs() < EPS
                    && (a.size.width - b.size.width).abs() < EPS
                    && (a.size.height - b.size.height).abs() < EPS,
                "styled paragraph rect {b:?} drifts from single-style rect {a:?} \
                 at byte {idx}..{next} — the 1-run default-RichStyle path must \
                 shape byte-identically to the single-style layout (D9 \
                 family/size inheritance)"
            );
        }
        idx = next;
    }

    // Also: the overall intrinsic widths agree (a coarse whole-paragraph check).
    use openapp_paint::Paragraph as _;
    let single_w = single.intrinsic_size().width;
    let styled_w = styled.intrinsic_size().width;
    assert!(
        (single_w - styled_w).abs() < EPS,
        "styled intrinsic width ({styled_w}) must match single-style \
         ({single_w}) for a 1-run default paragraph"
    );
}

#[test]
fn placeholder_seam_reserves_block_rect_without_overlap() {
    let eng = engine();
    let base = base_style();

    // A flow: "AB" text | inline block 40×20 | "CD" text.
    let block = Size {
        width: 40.0,
        height: 20.0,
    };
    let items = vec![
        StyledLayoutItem::text(
            "AB".to_string(),
            openapp_text::ShapedRunStyle::resolve(&plain_style()),
        ),
        StyledLayoutItem::placeholder(block),
        StyledLayoutItem::text(
            "CD".to_string(),
            openapp_text::ShapedRunStyle::resolve(&plain_style()),
        ),
    ];

    let para = eng.layout_styled_items(
        &items,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // (a) Exactly one placeholder rect, reserving the block's intrinsic size.
    let ph = para.placeholder_rects();
    assert_eq!(
        ph.len(),
        1,
        "exactly one placeholder rect must be reserved; got {} — a dropped \
         add_placeholder yields zero",
        ph.len()
    );
    let pr = ph[0];
    assert!(
        (pr.size.width - block.width).abs() < EPS,
        "placeholder rect width ({}) must reserve the block's intrinsic width ({})",
        pr.size.width,
        block.width
    );
    assert!(
        (pr.size.height - block.height).abs() < EPS,
        "placeholder rect height ({}) must reserve the block's intrinsic height ({})",
        pr.size.height,
        block.height
    );

    // (b) Surrounding text flowed AROUND the reserved block. Collect every rect
    // on the line via `selection_rects` over the full retained range (text runs
    // + the placeholder's reserved rect), separate the placeholder rect out (it
    // matches `placeholder_rects()`), and verify the TEXT rects do not
    // horizontally overlap the placeholder, with one text rect to its LEFT and
    // one to its RIGHT (document-order flow: AB | block | CD). The retained
    // text is "AB\u{FFFC}CD" (7 bytes — the placeholder's U+FFFC mirror is 3
    // UTF-8 bytes); querying the full range returns all line rects.
    let all = para.selection_rects(0..7);
    assert!(
        all.len() >= 3,
        "the full-line query must return the two text rects + the placeholder \
         rect; got {} rects: {all:?}",
        all.len()
    );
    let text_rects: Vec<Rect> = all.into_iter().filter(|r| !same_rect(*r, pr)).collect();
    assert!(
        text_rects.len() >= 2,
        "both surrounding text runs (AB and CD) must shape; got {} text rects: \
         {text_rects:?}",
        text_rects.len()
    );
    let mut saw_left = false;
    let mut saw_right = false;
    for tr in &text_rects {
        assert!(
            !rects_overlap_x(*tr, pr),
            "text rect {tr:?} horizontally overlaps the reserved placeholder rect \
             {pr:?} — the placeholder must reserve its own line-box space"
        );
        if tr.origin.x + tr.size.width <= pr.origin.x + EPS {
            saw_left = true; // text ends at/before the placeholder's left edge
        }
        if tr.origin.x + EPS >= pr.origin.x + pr.size.width {
            saw_right = true; // text starts at/after the placeholder's right edge
        }
    }
    assert!(
        saw_left,
        "a text run must sit to the LEFT of the placeholder (the leading 'AB'); \
         text rects: {text_rects:?}, placeholder: {pr:?}"
    );
    assert!(
        saw_right,
        "a text run must sit to the RIGHT of the placeholder (the trailing 'CD'); \
         text rects: {text_rects:?}, placeholder: {pr:?}"
    );
}

/// Two rects are "the same" within EPS on all four components (used to pick the
/// placeholder rect out of the full-line query).
fn same_rect(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < EPS
        && (a.origin.y - b.origin.y).abs() < EPS
        && (a.size.width - b.size.width).abs() < EPS
        && (a.size.height - b.size.height).abs() < EPS
}

/// Strict-interior HORIZONTAL overlap (shared edges do NOT count — abutting
/// text and placeholder on the baseline is correct flow, not an overlap; the
/// block and the surrounding text legitimately share the line's vertical
/// extent).
fn rects_overlap_x(a: Rect, b: Rect) -> bool {
    let a_left = a.origin.x;
    let a_right = a.origin.x + a.size.width;
    let b_left = b.origin.x;
    let b_right = b.origin.x + b.size.width;
    a_left + EPS < b_right && b_left + EPS < a_right
}
