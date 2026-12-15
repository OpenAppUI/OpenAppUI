//! **RDA-PP C2 — the STYLED layout path honours `ParagraphOptions::line_height`.**
//!
//! Owner files: `crates/openapp-text/src/layout.rs`
//! (`build_styled_skia_paragraph` / `build_tabbed_styled_skia_paragraph` /
//! `layout_styled_items_with_options` / `layout_styled_items_tabbed` /
//! `layout_styled_with_options` / `layout_styled_with_objects`) +
//! `layout_stub.rs` (compile-parity twin).
//!
//! Before this card the styled path documented `opts.line_height` as INERT
//! ("v1 honours ONLY `tab_width`"). It now applies the CSS `line-height`
//! analogue the SINGLE-STYLE path already ships (`translate_text_style` →
//! `set_height(mult)` + `set_height_override(true)`), routed through the
//! finiteness SSOT (`finite_positive_line_height`), on EVERY run of the
//! paragraph.
//!
//! # Semantics note (why NOT "~2× the default shape")
//!
//! Skia's `set_height(mult)` + `set_height_override(true)` makes the line box
//! `mult × font_size` — the RAW font-size multiple, NOT a multiple of the
//! font's NATURAL advance. On the pinned face the natural advance is
//! ~1.2 × font_size, so `line_height = 2.0` yields a line-top delta of
//! `2.0 × font_size` — a ~1.6× increase over the default, not 2×. That is
//! byte-for-byte the single-style path's established behaviour, so the
//! load-bearing, band-aid-immune oracle here is PARITY with the single-style
//! path (`layout_with_paragraph_options`) plus a material-increase floor —
//! never a hard-coded "2× taller". (The word-processor "2.0 = truly double
//! the natural advance" semantic is applied by the CONSUMER that computes the
//! multiplier it hands the engine — NOT this engine card.)
//!
//! Every assertion is a REAL observable read back through the shipped query
//! surface (`intrinsic_size`, `caret_rect`, `selection_rects`,
//! `placeholder_rects`) — never a return-value / bool proxy (AP#15). Each
//! test's rustdoc names the production revert that re-REDs it (AP#18).
//!
//! # Font choice
//!
//! Pinned to a core macOS system font at a concrete size so the shaped
//! metrics + line boxes are deterministic on the host.

use openapp_geo::Size;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, InlineObject, LaidOutParagraph, ObjectId, ObjectMeasureCache, ObjectMeasureCtx,
    ParagraphOptions, PlaceholderVerticalAlign, RichStyle, ShapedRunStyle as _, StyledLayoutItem,
    StyledString, TextLayoutEngine, TextStyle,
};
use std::any::Any;
use std::rc::Rc;

/// Sub-pixel-robust margin (logical px).
const EPS: f32 = 0.5;
const BASE_FAMILY: &str = "Helvetica Neue";
const FONT: f32 = 24.0;

fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(FONT, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

fn plain_item(t: &str) -> StyledLayoutItem {
    StyledLayoutItem::text(t.to_string(), RichStyle::default().resolve())
}

fn opts_lh(lh: f32) -> ParagraphOptions {
    ParagraphOptions::default().with_line_height(Some(lh))
}

/// Distinct visual-line TOP y-coordinates, ascending, read back through the
/// shipped `selection_rects` surface (Skia `get_rects_for_range`). Dedupes
/// rects that share a line (each visual line is one top).
fn line_tops(p: &LaidOutParagraph, len: usize) -> Vec<f32> {
    let mut ys: Vec<f32> = p
        .selection_rects(0..len)
        .iter()
        .map(|r| r.origin.y)
        .collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < EPS);
    ys
}

/// The inter-line advance (top-to-top of the first two visual lines).
fn line_delta(p: &LaidOutParagraph, len: usize) -> f32 {
    let tops = line_tops(p, len);
    assert!(
        tops.len() >= 2,
        "harness sanity: need >= 2 visual lines to read a line delta; got {} tops",
        tops.len()
    );
    tops[1] - tops[0]
}

// A body that SOFT-WRAPS to >= 3 lines at WRAP_W on the pinned face.
const BODY: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
const WRAP_W: f32 = 220.0;

// ─────────────────────────────────────────────────────────────────────────
// (a) line_height = 2.0 makes the wrapped styled paragraph materially taller,
//     BYTE-FOR-BYTE matching the single-style path's response.
// ─────────────────────────────────────────────────────────────────────────

/// AP#18: revert the `set_height`/`set_height_override` block in
/// `build_styled_skia_paragraph` → the styled line box stays at natural
/// metrics and both the "taller" and "parity" assertions RE-RED.
#[test]
fn styled_line_height_2x_makes_wrapped_paragraph_taller_matching_single_style() {
    let eng = engine();
    let base = base_style();
    let len = BODY.len();
    let items = [plain_item(BODY)];

    let def = eng.layout_styled_items_with_options(
        &items,
        &base,
        WRAP_W,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let tall = eng.layout_styled_items_with_options(
        &items,
        &base,
        WRAP_W,
        opts_lh(2.0),
        openapp_geo::LayoutDirection::Ltr,
    );

    // Sanity: BODY genuinely wraps to >= 3 visual lines at WRAP_W (a
    // single-line paragraph would not respond to a line-height multiplier).
    assert!(
        line_tops(&def, len).len() >= 3,
        "harness sanity: BODY must wrap to >= 3 lines at {WRAP_W}px; got {} tops",
        line_tops(&def, len).len()
    );

    let d0 = line_delta(&def, len);
    let d2 = line_delta(&tall, len);

    // The inter-line advance under line_height=2.0 is the RAW font-size
    // multiple: 2.0 * FONT. (NOT 2× the natural advance — see the module
    // note.) This is exactly what `set_height(2.0)` + override produces.
    assert!(
        (d2 - 2.0 * FONT).abs() < 1.0,
        "line_height=2.0 must set the styled line box to 2.0*font_size={} px; \
         got d2={d2} (default d0={d0})",
        2.0 * FONT
    );

    // Material increase vs the default (natural ~1.2*font_size ⇒ ratio ~1.6).
    // The >1.4 floor mirrors the single-style precedent
    // (`p64_text_line_height_2x_makes_multiline_paragraph_taller`).
    assert!(
        d2 > d0 * 1.4,
        "line_height=2.0 must materially widen the inter-line advance \
         (> {} ); got d2={d2} vs d0={d0} — the multiplier is being dropped on \
         the styled path",
        d0 * 1.4
    );
    assert!(
        tall.intrinsic_size().height > def.intrinsic_size().height * 1.4,
        "line_height=2.0 must materially grow the total height (> {} ); got \
         {} vs default {}",
        def.intrinsic_size().height * 1.4,
        tall.intrinsic_size().height,
        def.intrinsic_size().height
    );

    // PARITY: a 1-run default-`RichStyle` flow shapes byte-identically to the
    // single-style path (D9), so the styled line-height response must EQUAL
    // the single-style `layout_with_paragraph_options` response, height and
    // line-delta, at both default and 2.0. THIS is the band-aid-immune oracle
    // (a half-honoured styled path breaks parity even if it happened to grow).
    let ss_def = eng.layout_with_paragraph_options(
        BODY,
        &base,
        WRAP_W,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let ss_two = eng.layout_with_paragraph_options(
        BODY,
        &base,
        WRAP_W,
        opts_lh(2.0),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        (def.intrinsic_size().height - ss_def.intrinsic_size().height).abs() < EPS,
        "styled default height must equal single-style default height; got {} vs {}",
        def.intrinsic_size().height,
        ss_def.intrinsic_size().height
    );
    assert!(
        (tall.intrinsic_size().height - ss_two.intrinsic_size().height).abs() < EPS,
        "styled line_height=2.0 height must equal single-style 2.0 height \
         (parity); got {} vs {}",
        tall.intrinsic_size().height,
        ss_two.intrinsic_size().height
    );
    assert!(
        (d2 - line_delta(&ss_two, len)).abs() < EPS,
        "styled 2.0 line-delta must equal single-style 2.0 line-delta; got {} vs {}",
        d2,
        line_delta(&ss_two, len)
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (b) ParagraphOptions::default() is byte-identical to the pre-change shape.
// ─────────────────────────────────────────────────────────────────────────

/// The default-forward `layout_styled_items` (no opts) and the new
/// `layout_styled_items_with_options(default)` must shape IDENTICALLY — the
/// default path makes no `set_height` call, so the pre-card goldens do not
/// move. AP#18: this arm stays GREEN under the revert (it asserts the
/// unchanged default path); the height/caret equalities pin that the new opts
/// plumbing did not perturb the default shape.
#[test]
fn styled_default_options_are_byte_identical_to_no_options() {
    let eng = engine();
    let base = base_style();
    let len = BODY.len();
    let items = [plain_item(BODY)];

    let no_opts = eng.layout_styled_items(&items, &base, WRAP_W, openapp_geo::LayoutDirection::Ltr);
    let default_opts = eng.layout_styled_items_with_options(
        &items,
        &base,
        WRAP_W,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );

    assert!(
        (no_opts.intrinsic_size().height - default_opts.intrinsic_size().height).abs() < EPS,
        "default opts height must match the no-opts shape; got {} vs {}",
        default_opts.intrinsic_size().height,
        no_opts.intrinsic_size().height
    );
    assert!(
        (no_opts.intrinsic_size().width - default_opts.intrinsic_size().width).abs() < EPS,
        "default opts width must match the no-opts shape"
    );
    for b in [0usize, 6, 11, len] {
        let a = no_opts.caret_rect(BytePos(b.min(len)));
        let c = default_opts.caret_rect(BytePos(b.min(len)));
        assert!(
            (a.origin.x - c.origin.x).abs() < EPS && (a.origin.y - c.origin.y).abs() < EPS,
            "default-opts caret at byte {b} must match no-opts; got ({},{}) vs ({},{})",
            c.origin.x,
            c.origin.y,
            a.origin.x,
            a.origin.y
        );
    }

    // And the model entry `layout_styled` forwards default too.
    let model = StyledString::with_text(BODY, RichStyle::default());
    let via_model = eng.layout_styled(&model, &base, WRAP_W, openapp_geo::LayoutDirection::Ltr);
    let via_model_opts = eng.layout_styled_with_options(
        &model,
        &base,
        WRAP_W,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        (via_model.intrinsic_size().height - via_model_opts.intrinsic_size().height).abs() < EPS,
        "layout_styled_with_options(default) must equal layout_styled; got {} vs {}",
        via_model_opts.intrinsic_size().height,
        via_model.intrinsic_size().height
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (c) non-finite / non-positive multipliers are REJECTED to natural metrics.
// ─────────────────────────────────────────────────────────────────────────

/// AP#18: revert the SSOT guard to a raw `set_height(opts.line_height.unwrap())`
/// and the NaN/0.0/-1.0/+Inf arms shape to a poisoned / absurd height → RED.
/// (With the SSOT `finite_positive_line_height` in place they collapse to the
/// natural-metric default, byte-identical.)
#[test]
fn styled_pathological_line_height_collapses_to_natural_metrics() {
    let eng = engine();
    let base = base_style();
    let len = BODY.len();
    let items = [plain_item(BODY)];

    let natural = eng.layout_styled_items_with_options(
        &items,
        &base,
        WRAP_W,
        ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    );
    let nat_h = natural.intrinsic_size().height;
    let nat_d = line_delta(&natural, len);

    for bad in [f32::NAN, 0.0, -1.0, -0.0, f32::INFINITY, f32::NEG_INFINITY] {
        let laid = eng.layout_styled_items_with_options(
            &items,
            &base,
            WRAP_W,
            opts_lh(bad),
            openapp_geo::LayoutDirection::Ltr,
        );
        let h = laid.intrinsic_size().height;
        assert!(
            h.is_finite() && (h - nat_h).abs() < EPS,
            "pathological line_height={bad} must collapse to natural height \
             {nat_h}; got {h}"
        );
        assert!(
            (line_delta(&laid, len) - nat_d).abs() < EPS,
            "pathological line_height={bad} must collapse to natural line \
             delta {nat_d}; got {}",
            line_delta(&laid, len)
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// (d) tab-bearing styled items + line_height COMPOSE: taller lines, stops
//     still aligned (line-height is vertical-only; the tab-stop x-grid is
//     untouched).
// ─────────────────────────────────────────────────────────────────────────

/// AP#18: revert the `set_height` block in `build_tabbed_styled_skia_paragraph`
/// → the tabbed line box stays at natural metrics and the "taller" assertion
/// RE-REDs (the x-alignment assertion stays green — it is the invariant).
#[test]
fn styled_tabs_and_line_height_compose() {
    let eng = engine();
    let base = base_style();
    const TW: f32 = 80.0;
    // "a\tb\tc" — two tabs; 'b' lands on the first stop, 'c' on the second.
    let items = [plain_item("a\tb\tc")];

    let tab_opts = ParagraphOptions::default().with_tab_width(Some(TW));
    let tab_tall = ParagraphOptions::default()
        .with_tab_width(Some(TW))
        .with_line_height(Some(2.0));

    let flat = eng.layout_styled_items_with_options(
        &items,
        &base,
        f32::INFINITY,
        tab_opts,
        openapp_geo::LayoutDirection::Ltr,
    );
    let tall = eng.layout_styled_items_with_options(
        &items,
        &base,
        f32::INFINITY,
        tab_tall,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Vertical: the tabbed line box grows with the multiplier.
    assert!(
        tall.intrinsic_size().height > flat.intrinsic_size().height * 1.4,
        "line_height=2.0 must grow the TABBED line box (> {} ); got {} vs {}",
        flat.intrinsic_size().height * 1.4,
        tall.intrinsic_size().height,
        flat.intrinsic_size().height
    );

    // Horizontal INVARIANT: the tab stop x-grid is line-height-independent.
    // 'b' is source byte 2 (a=0, \t=1, b=2); 'c' is byte 4. Their left edges
    // must sit on the stop multiples AND be identical between the two layouts.
    let x_of = |p: &LaidOutParagraph, b: usize| -> f32 {
        p.selection_rects(b..b + 1)
            .first()
            .map(|r| r.origin.x)
            .unwrap_or(f32::NAN)
    };
    let bx_flat = x_of(&flat, 2);
    let bx_tall = x_of(&tall, 2);
    let cx_flat = x_of(&flat, 4);
    let cx_tall = x_of(&tall, 4);
    assert!(
        (bx_flat - TW).abs() < EPS && (cx_flat - 2.0 * TW).abs() < EPS,
        "harness sanity: 'b' must land on stop {TW} and 'c' on {}; got b={bx_flat} c={cx_flat}",
        2.0 * TW
    );
    assert!(
        (bx_flat - bx_tall).abs() < EPS && (cx_flat - cx_tall).abs() < EPS,
        "line_height must NOT move the tab-stop x-grid; b {bx_flat}->{bx_tall}, \
         c {cx_flat}->{cx_tall}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (e) the objects path honours the multiplier.
// ─────────────────────────────────────────────────────────────────────────

struct FixedSize(Size);

fn measure_fixed(_id: ObjectId, payload: &Rc<dyn Any>, _ctx: &ObjectMeasureCtx) -> Size {
    payload
        .downcast_ref::<FixedSize>()
        .map(|f| f.0)
        .unwrap_or(Size {
            width: 0.0,
            height: 0.0,
        })
}

/// AP#18: reverting the `build_styled_skia_paragraph` `set_height` block (which
/// the objects path shares via `layout_styled_items_with_options`) RE-REDs the
/// "taller" assertion.
#[test]
fn styled_objects_path_honours_line_height() {
    let eng = engine();
    let base = base_style();
    // Two hard lines so a line-height multiplier is observable; an object on
    // the first line.
    let mut m = StyledString::with_text("AB\nCD", RichStyle::default());
    m.insert_object(
        BytePos(1),
        Rc::new(FixedSize(Size {
            width: 20.0,
            height: 10.0,
        })) as Rc<dyn Any>,
    );
    let objects: Vec<InlineObject> = m
        .objects()
        .map(|(id, pos, payload)| {
            InlineObject::new(
                id,
                pos,
                m.object_version(id).expect("live object has a version"),
                payload,
            )
            .with_align(PlaceholderVerticalAlign::Baseline)
        })
        .collect();

    let mut c1 = ObjectMeasureCache::new();
    let mut c2 = ObjectMeasureCache::new();
    let def = eng.layout_styled_with_objects(
        &m,
        &objects,
        &base,
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut c1,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );
    let tall = eng.layout_styled_with_objects(
        &m,
        &objects,
        &base,
        f32::INFINITY,
        opts_lh(2.0),
        &mut c2,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert!(
        tall.paragraph().intrinsic_size().height > def.paragraph().intrinsic_size().height * 1.4,
        "line_height=2.0 must grow the objects-path paragraph height (> {} ); \
         got {} vs {}",
        def.paragraph().intrinsic_size().height * 1.4,
        tall.paragraph().intrinsic_size().height,
        def.paragraph().intrinsic_size().height
    );
    // The reserved object rect still exists (composition did not drop it).
    assert_eq!(
        tall.paragraph().placeholder_rects().len(),
        1,
        "the object placeholder must survive the line-height path"
    );
}
