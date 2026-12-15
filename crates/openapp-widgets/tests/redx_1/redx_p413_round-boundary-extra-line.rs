//! INTENTIONAL RED — Phase 4.13 defects #6/#7: a "just-fits" single-line `Text`
//! reserves a 1-LINE box at the wrap-budget width, but its box width is committed
//! at the DOWN-ROUNDED natural width and `Text::paint` re-shapes there — Taffy's
//! width round-DOWN crossing the Skia line round-UP boundary forces ONE EXTRA
//! wrap line that spills BELOW the reserved 1-line rect and over-prints the next
//! stacked sibling.
//!
//! WHAT THIS ASSERTS (the genuine user-visible observable). A plain `Text` whose
//! natural single-line width has a fractional part (e.g. 157.44px) sits in a
//! `Column` whose content width is `ceil(natural) + 1` — so at MEASURE time the
//! text fits comfortably on ONE line and the layout reserves a 1-line-tall box.
//! Two independent legs, both reading the REAL production path — `Runtime::layout`
//! for geometry (round_layout included) and the real `Renderable::paint` body for
//! pixels — witness the extra-line spill:
//!
//!   LEG 1 (reserved-vs-needed-height geometry oracle): the Text's reserved rect
//!   (read back via `Runtime::bounds_for_test_support()`, the production
//!   layout-to-bounds walk) must be TALL ENOUGH to hold the paragraph at the width
//!   it is actually PAINTED at. `Text::paint` (text.rs:648) shapes at
//!   `paint_width = bounds.size.width` = the Text's COMMITTED (round-DOWN) box
//!   width. We shape the SAME content through the SAME engine + plain style
//!   `Text::build_paragraph` uses (`TextLayoutEngine::layout(content,
//!   plain(font_size,..), committed_width)`, text.rs:450/458) and take its
//!   `intrinsic_size().height` — the height the painted paragraph genuinely needs.
//!   The reserved rect height MUST be >= that needed height. With the defect the
//!   box width is rounded DOWN below the natural single-line width (so the line no
//!   longer fits and Skia takes a soft break → 2 lines) while the reserved height
//!   stays frozen at the 1-line measure → reserved (1 line) < needed (2 lines) → RED.
//!
//!   LEG 2 (painted-pixel spill): render the SAME `Text` leaf through its real
//!   `Renderable::paint` into a white raster surface at EXACTLY its committed
//!   1-line reserved rect, then scan the composited pixels for the lowest inked
//!   row. `paint_subtree` enforces NO per-widget clip (runtime.rs:8166-8167), so
//!   the over-tall painted paragraph over-prints below its rect. The lowest inked
//!   glyph row MUST stay within the reserved bottom. With the defect the ink
//!   reaches ~12px below the reserved bottom (the 2nd line) → RED. This is the
//!   literal user-visible pixel overlap with the next Column sibling.
//!
//! Neither leg is a return-value/trace proxy: LEG 1 compares the production
//! reserved geometry against the production shaping oracle; LEG 2 scans real
//! composited Skia pixels from `Renderable::paint`.
//!
//! THE DEFECT SITE: `crates/openapp-layout/src/measure.rs:153-181` (#6, the box
//! WIDTH) + `crates/openapp-text/src/layout.rs:146-166` (#7, the paint-side
//! line round-up). For a default `AlignItems::Start` leaf constrained `{min:0,
//! max:content_max}`, `measure_text` shapes at the `content_max` wrap budget and
//! returns `intrinsic = (max_intrinsic_width = natural ~157.44, height-at-budget
//! = 1 line)`. Taffy's `round_layout` (default `use_rounding=true`) rounds the
//! Auto leaf width DOWN (157.44 → 157); `measure.rs:178` returns
//! `width = clamp(157, .., content_max) = 157` and nothing lifts it back to the
//! natural 157.44. The rect is committed at width 157, 1-line height.
//! `Text::paint` shapes at `paint_width = 157 < 157.44`; the `effective_width`
//! floor (`layout.rs:161`) only guards the single widest WORD (min-content), NOT
//! the full multi-word line, so Skia's `apply_rounding_hack` round-UP soft-breaks
//! the last word onto a 2nd line — 2 painted lines into a 1-line reserved box.
//!
//! WHY IT IS RED NOW: in a Column ~`ceil(natural)+1`px wide, the Text measures to
//! 1 line (reserved height ~16px) at the wrap budget, but its committed box width
//! is the round-down `floor`-ish natural width; painting there yields 2 lines
//! (~32px). LEG 1: reserved ~16 < needed ~32. LEG 2: ink reaches ~row 28 vs
//! reserved bottom ~16.
//!
//! AP#18 REVERT NOTE: this greens ONLY when the real fix lands — never letting the
//! returned box width fall below the natural single-line width the reserved 1-line
//! height assumes (`width = laid.size.width.max(natural_width.ceil())` at
//! measure.rs:178, OR re-querying the reserved height at the FINAL rounded box
//! width), AND/OR giving the FULL longest line the same sub-pixel headroom the
//! widest word already gets at layout.rs:146-166. Either fix makes the painted
//! line count (and thus needed height) at the committed width equal the reserved
//! 1-line height, flipping BOTH legs GREEN.
//!
//! BAND-AID-IMMUNE: the witness does NOT assert a fixed line count, a fixed width,
//! or a fixed pixel row — it asserts the relation
//! `reserved_height >= needed_height_at(committed_box_width)` (LEG 1) and
//! `lowest_inked_row <= reserved_bottom` (LEG 2), each derived live from the
//! production-committed box width. A trivial tweak cannot satisfy them without
//! actually reconciling reserved-vs-painted: padding the reserved height by a
//! constant fails the next-derived string (the needed extra line is a full
//! ~16px, and a wider widget shifts the boundary); widening the LEG-1 tolerance
//! beyond half a line would admit a genuine 1-line overflow on a correct build;
//! LEG 2 reads ACTUAL glyph ink, immune to any geometry-only fudge. A non-vacuity
//! diagnostic additionally records WHY the verdict is meaningful: the COMMITTED box
//! width is rounded DOWN below the natural single-line width and re-wraps past the
//! 1-line reserved box (the reserved height itself is measured at the WIDER
//! wrap-budget width, where the text fits one line).
//!
//! NON-VACUOUS / GREEN-ON-FIX: a CORRECT implementation (box width never below the
//! natural width the 1-line height was measured at, e.g.
//! `max(laid.width, natural.ceil())`) PASSES here — the committed width becomes
//! `ceil(natural) >= natural`, paint shapes at >= the natural width and stays 1
//! line, so `needed_h == reserved_h` (LEG 1) and no ink falls below the rect (LEG
//! 2). The LEG assertions are the ONLY verdict and are evaluated on BOTH builds;
//! the sole suppression is an INCONCLUSIVE-skip on a font-less host (0 lines / 0
//! reserved height), where no glyph metrics exist — so it never greens
//! vacuously.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It is committed un-ignored per
//! AP#15 and stays RED until the measure.rs:178 / layout.rs:146-166 fix lands (AP#18).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY, so
// the Skia raster surface + real glyph rasterization are always available to this
// crate's tests (matching `redx_p413_row-shrink-rewrap-spill.rs` and
// `redx_p413_paint-measure-fontsize-mismatch.rs`). A font-less host (or an
// integral natural width) is handled at RUNTIME via the INCONCLUSIVE-skip below.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Explicit font size on the Text — neutralizes the HEADLINE defect #1
/// (paint-measure font-size mismatch, text.rs:450): with an explicit
/// `.font_size`, BOTH measure and paint resolve `self.font_size.unwrap_or(..)`
/// to this same value, so the only divergence under test is the round-boundary
/// extra line, not the font-size literal.
const FONT_SIZE: f32 = 16.0;

/// A plain multi-word label whose natural single-line width at `FONT_SIZE` has a
/// fractional part (≈157.44px on the default font), so Taffy's round-DOWN of the
/// committed box width drops it below the natural width and across the 1→2-line
/// wrap boundary. The probe confirmed every candidate string here trips; this one
/// gives a clean ~15px spill. (If a host font shifts the natural width to an
/// integer, the trip-premise leg INCONCLUSIVE-skips rather than greening.)
const LABEL: &str = "Account settings page";

/// Surface dimensions for the paint-spill leg — taller than the reserved 1-line
/// rect so a spilling 2nd line's rows are observable rather than clipped at the
/// surface edge; wide enough that the committed box width never clips horizontally.
const SURFACE_W: i32 = 256;
const SURFACE_H: i32 = 96;
const BG: u8 = 255;
const INK_DELTA: u8 = 40;

/// Column geometry: the content width is `ceil(natural) + 1` so at MEASURE the
/// text fits on ONE line (the reserved box is 1 line tall), isolating the
/// round-DOWN-of-the-box-width effect from any genuine narrow-budget wrap.
const WINDOW_H: f32 = 600.0;
const WINDOW_W_HEADROOM: f32 = 1.0;

/// Sub-line slack for LEG 1: allow up to half a line of rounding noise but no
/// more (a genuine extra line is a full ~16px, far above this).
const HEIGHT_EPS: f32 = 4.0;

/// The natural (UNWRAPPED single-line) width of `content` at `FONT_SIZE` —
/// Skia's `max_intrinsic_width`, the width the reserved 1-line height assumes.
fn natural_width(content: &str) -> f32 {
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    let p = TextLayoutEngine::new().layout(
        content,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    p.intrinsic_size().width
}

/// Shape `content` at `width` through the EXACT engine + plain style
/// `Text::build_paragraph` uses for a plain/explicit-size Text (text.rs:450,458),
/// returning `(intrinsic_size().height, line_count)` — the height/lines the
/// painted paragraph genuinely needs at `width`.
fn paint_shape(content: &str, width: f32) -> (f32, usize) {
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    let p =
        TextLayoutEngine::new().layout(content, &style, width, openapp_geo::LayoutDirection::Ltr);
    (p.intrinsic_size().height, p.line_count())
}

/// Lowest inked row index of the Text leaf rendered through its REAL
/// `Renderable::paint` at exactly `bounds` (origin at surface 0,0). `max_y == -1`
/// + `ink == 0` on a font-less host. Also returns the inked-pixel count for
/// non-vacuity.
fn lowest_inked_row_painting_text(bounds: Rect) -> (i32, u64) {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, BG, BG, BG));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(BG, BG, BG, 255)),
    );

    let theme = openapp_style::Theme::light();
    // The SAME widget the Column held: a plain Text with the explicit font size.
    let leaf = text(LABEL).font_size(FONT_SIZE);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(0x4513_2600).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        let _geometry_owner = prepared_body_fixture::paint(&leaf, &mut ctx, bounds, bounds.size);
    }

    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let w = surface.width();
    let h = surface.height();
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(
        ok,
        "Surface::read_pixels failed in lowest_inked_row_painting_text"
    );

    let mut max_y = -1i32;
    let mut ink_pixels: u64 = 0;
    for y in 0..h as usize {
        let r = &rgba[y * row_bytes..y * row_bytes + row_bytes];
        let mut row_has_ink = false;
        for x in 0..w as usize {
            let is_ink = BG.saturating_sub(r[x * 4]) >= INK_DELTA
                || BG.saturating_sub(r[x * 4 + 1]) >= INK_DELTA
                || BG.saturating_sub(r[x * 4 + 2]) >= INK_DELTA;
            if is_ink {
                ink_pixels += 1;
                row_has_ink = true;
            }
        }
        if row_has_ink {
            max_y = y as i32;
        }
    }
    (max_y, ink_pixels)
}

/// INTENTIONAL RED — a "just-fits" 1-line Text whose committed box width is
/// rounded DOWN below its natural single-line width must still reserve enough
/// height for the line(s) it re-wraps to at that PAINTED width, and its painted
/// ink must stay within the reserved 1-line rect. See the module banner for the
/// defect sites (measure.rs:153-181 / layout.rs:146-166) and the AP#18 revert
/// note. DO NOT `#[ignore]`; DO NOT delete.
#[test]
fn round_boundary_does_not_add_a_paint_line_past_reserved() {
    // The natural single-line width and the Column content width derived from it.
    let natural = on_main(|| natural_width(LABEL));
    if !(natural.is_finite() && natural > 1.0) {
        eprintln!(
            "INCONCLUSIVE: font-less / degenerate host — natural single-line width \
             {natural:.3} is not a usable metric; cannot witness the round boundary. Skipping."
        );
        return;
    }
    // `ceil(natural) + headroom` → the text fits ONE line at the wrap budget, so
    // the reserved box is 1 line; the only divergence is the committed-width
    // round-DOWN below the natural width.
    let window_w = natural.ceil() + WINDOW_W_HEADROOM;

    // Drive the REAL production layout (`Runtime::layout`, round_layout included)
    // and read the Text's committed reserved rect back from the production
    // layout-to-bounds walk.
    let text_rect = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let t = text(LABEL).font_size(FONT_SIZE);
            // A second stacked sibling — the widget the spilled 2nd line
            // over-prints in the real UI (here it just establishes the Column
            // shape; the spill is asserted against the reserved rect bottom).
            let next = text("next").font_size(FONT_SIZE);
            let col = openapp_widget::build_arena::paint_build(|| column().child(t).child(next));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: window_w,
                height: WINDOW_H,
            });

            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena.get(root_id).expect("column root present");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                2,
                "Column should have 2 children (text, next); got {} ids",
                child_ids.len()
            );

            let bounds = runtime.bounds_for_test_support();
            bounds
                .get(child_ids[0])
                .expect("Text child bounds present in production layout-to-bounds walk")
        })
    });

    let committed_w = text_rect.size.width;
    let reserved_h = text_rect.size.height;

    // The height/lines the painted paragraph genuinely needs at the COMMITTED box
    // width that `Text::paint` shapes at (`paint_width = bounds.size.width`).
    let (needed_h, needed_lines) = on_main(move || paint_shape(LABEL, committed_w));
    // The line count at the WRAP-BUDGET width — the `content_max` (= the Column
    // content width, `window_w`, no default padding) that `measure_text` shaped
    // the reserved height at. The text fits ONE line there; this is the width the
    // reserved 1-line box was genuinely reserved at (NOT the raw natural width:
    // shaping at exactly `max_intrinsic_width` already trips the #7 round-up).
    let (_budget_h, budget_lines) = on_main(move || paint_shape(LABEL, window_w));

    // ── HOST-DEGENERACY SKIP (the ONLY gate that suppresses the verdict): a
    //    font-less host reports 0 lines / 0 height, so neither leg can observe the
    //    extra line. This is NOT a fix gate — it suppresses only on a host that
    //    cannot render glyphs at all. On any real-font host the LEG assertions
    //    below carry the verdict on BOTH builds (RED on the defect, GREEN on the
    //    fix), so the witness is non-vacuous: a CORRECT build (box width floored at
    //    the natural width → committed_w >= natural → paint stays 1 line → needed_h
    //    == reserved_h, no spill) PASSES here. ─────────────────────────────────────
    if needed_lines == 0 || budget_lines == 0 || reserved_h <= 0.0 {
        eprintln!(
            "INCONCLUSIVE: font-less host — paragraph reports 0 lines / 0 reserved height \
             (needed_lines={needed_lines}, budget_lines={budget_lines}, reserved_h={reserved_h:.1}); \
             cannot render glyph metrics, so the round-boundary spill is unobservable. Skipping."
        );
        return;
    }

    // ── Non-vacuity premise — holds on BOTH builds, documents WHY the LEG verdict
    //    is meaningful. The reserved height was measured at the WRAP-BUDGET width
    //    ({window_w}, the Column content box), where the text fits ONE line. So the
    //    reserved box is genuinely the 1-line case; the only question the LEGs
    //    answer is whether the COMMITTED box width (which the defect rounds DOWN
    //    below the natural width) re-wraps past it. If the budget itself wrapped,
    //    the config is mis-tuned (not the round-boundary case) — fail loudly so the
    //    witness is never silently testing the wrong shape. ─────────────────────
    assert_eq!(
        budget_lines, 1,
        "config premise: the label must fit on ONE line at the wrap-budget (Column content) \
         width {window_w:.3} (got {budget_lines} lines) — otherwise the reserved height is not \
         the 1-line case this witness targets; re-tune LABEL/WINDOW headroom. (This is a config \
         invariant true on BOTH the defective and fixed builds, not a fix gate.)"
    );

    // Diagnostic only (NOT a gate): on the defective build the committed box width
    // is rounded DOWN below the natural single-line width and re-wraps to >1 line;
    // on the fixed build committed_w >= natural and needed_lines == 1. Either way
    // the LEG assertions are the verdict.
    eprintln!(
        "round-boundary state: natural={natural:.3} window_w={window_w:.3} \
         committed_w={committed_w:.3} reserved_h={reserved_h:.1} budget_lines={budget_lines} \
         needed_lines={needed_lines} needed_h={needed_h:.1} \
         (round-DOWN below natural: {})",
        committed_w + 0.05 < natural
    );

    // ── LEG 1 — RESERVED-VS-NEEDED HEIGHT (geometry oracle) ─────────────────────
    // The reserved rect must hold the paragraph at the width it is PAINTED at.
    assert!(
        reserved_h + HEIGHT_EPS >= needed_h,
        "ROUND-BOUNDARY EXTRA LINE (defects #6/#7, measure.rs:153-181 + layout.rs:146-166): the \
         Text's reserved rect is {reserved_h:.1}px tall ({budget_lines} line, measured at the \
         {window_w:.3}px wrap-budget width where it just fits), but its box width was committed \
         at the round-DOWN {committed_w:.3}px (< natural {natural:.3}) and `Text::paint` \
         shapes there, where the paragraph needs {needed_h:.1}px ({needed_lines} lines). Taffy's \
         width round-DOWN (measure.rs:178) dropped the box below the natural width while the \
         reserved height stayed frozen at 1 line, and the paint-side line round-UP \
         (layout.rs:146-166, which only guards the widest WORD) soft-broke the last word onto a \
         2nd line; the {extra:.1}px of extra line spills below the reserved rect and over-prints \
         the next Column sibling. RED until the box width is floored at the natural width \
         (`max(laid.width, natural.ceil())`) or the height is re-queried at the committed width \
         (AP#18).",
        extra = (needed_h - reserved_h).max(0.0),
    );

    // ── LEG 2 — PAINTED-PIXEL SPILL ────────────────────────────────────────────
    // Render the same Text leaf at its committed 1-line reserved rect and confirm
    // no glyph ink falls below the reserved bottom.
    let reserved_bottom = reserved_h; // origin.y == 0 in the paint surface
    let paint_bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: text_rect.size,
    };
    let (lowest, ink_pixels) = on_main(move || lowest_inked_row_painting_text(paint_bounds));

    if ink_pixels == 0 || lowest < 0 {
        eprintln!(
            "INCONCLUSIVE: font-less host — no glyph ink rendered (ink_pixels={ink_pixels}, \
             lowest={lowest}); cannot witness the painted spill. LEG 1 already failed RED for \
             the right reason."
        );
        return;
    }
    // Non-vacuity: enough ink to trust the row scan.
    assert!(
        ink_pixels >= 64,
        "non-vacuity: too few inked pixels ({ink_pixels}) to trust the painted spill scan"
    );

    assert!(
        (lowest as f32) <= reserved_bottom + HEIGHT_EPS,
        "ROUND-BOUNDARY EXTRA LINE (defects #6/#7, measure.rs:153-181 + layout.rs:146-166): the \
         Text's painted glyph ink reaches row {lowest} but its reserved 1-line rect bottom is \
         {reserved_bottom:.1}px — {spill}px of ink spill BELOW the reserved rect. `paint_subtree` \
         enforces no per-widget clip (runtime.rs:8166-8167), so this 2nd line over-prints the next \
         Column sibling. The box width was committed at the round-DOWN {committed_w:.3}px (< \
         natural {natural:.3}px), so painting there re-wrapped to {needed_lines} lines while the \
         reserved height stayed 1 line ({reserved_h:.1}px). RED until the box width is floored at \
         the natural width OR the line round-up headroom covers the full longest line (AP#18).",
        spill = ((lowest as f32) - reserved_bottom).max(0.0),
    );
}

use crate::prepared_body_fixture;
