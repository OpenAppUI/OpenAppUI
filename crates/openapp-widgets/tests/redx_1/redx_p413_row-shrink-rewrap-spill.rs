//! INTENTIONAL RED — Phase 4.13 defects #2/#3: a width-filling `Text` in a
//! main-axis-shrunk `Row` re-wraps (at PAINT time) to MORE lines than its
//! frozen reserved height holds, so the extra line(s) spill BELOW the Text's
//! reserved rect and over-print whatever sits beneath the Row.
//!
//! sizing-ssot-32: the mounting `row()` carries an EXPLICIT
//! `.align(AlignItems::Start)` opt-out so the S3 bare-row Stretch default does
//! not inflate the Text leaf's cross (height) extent to the full viewport
//! (600px), which would swamp the width-resolved reservation this witness
//! measures. The opt-out restores the pre-S3 cross geometry with the
//! both-sided reservation assertion byte-identical (an anchor, not a weaken —
//! the height-reservation contract itself is untouched by S3).
//!
//! WHAT THIS ASSERTS (the genuine user-visible observable). A `Row` holds a
//! long width-filling `Text` plus a fixed-width `Button` sibling. The two
//! together exceed the Row's width, so Taffy must shrink something. The
//! defect's GROW-FILL override (`layout_ctx.rs:515-525`) has flipped the
//! width-filling Text's `flex_shrink` from 0.0 to 1.0, so Taffy shrinks the
//! TEXT's main-axis WIDTH while leaving its cross-axis HEIGHT frozen at the
//! height pre-measured at the UN-shrunk width. Two independent legs, both
//! reading the REAL production path — `Runtime::layout` for geometry and the
//! real `Renderable::paint` body for pixels — witness the spill:
//!
//!   LEG 1 (reserved-vs-needed-height geometry oracle): the Text's reserved
//!   rect (read back via `Runtime::bounds_for_test_support()`, the production
//!   layout-to-bounds walk) must be TALL ENOUGH to hold the paragraph at the
//!   width it is actually PAINTED at. `Text::paint` (text.rs:648) shapes at
//!   `paint_width = bounds.size.width` = the Text's RESOLVED (shrunk) width.
//!   We shape the SAME content through the SAME engine
//!   (`TextLayoutEngine::layout(content, plain(font_size,..), resolved_width)`,
//!   exactly what `Text::build_paragraph` does, text.rs:450/458) and take its
//!   `intrinsic_size().height` — the height the painted paragraph genuinely
//!   needs. The reserved rect height MUST be >= that needed height. With the
//!   defect the Text shrinks across a wrap boundary (4 lines -> 6 lines) while
//!   the reserved height stays frozen at the 4-line measure -> reserved < needed
//!   -> RED.
//!
//!   LEG 2 (painted-pixel spill): render the SAME `Text` leaf through its real
//!   `Renderable::paint` into a white raster surface at EXACTLY its resolved
//!   reserved rect, then scan the composited pixels for the lowest inked row.
//!   `paint_subtree` enforces NO per-widget clip (runtime.rs:8166-8167), so the
//!   over-tall painted paragraph over-prints below its rect. The lowest inked
//!   glyph row MUST stay within the reserved bottom. With the defect the ink
//!   reaches ~31px below the reserved bottom -> RED. This is the literal
//!   user-visible pixel overlap with the widget beneath the Row.
//!
//! Neither leg is a return-value/trace proxy: LEG 1 compares the production
//! reserved geometry against the production shaping oracle; LEG 2 scans real
//! composited Skia pixels from `Renderable::paint`.
//!
//! THE DEFECT SITE: `crates/openapp-layout/src/layout_ctx.rs:515-525`. In
//! `compute_flex_inner`, any `flex_grow == 0.0` leaf whose pre-measured main
//! extent reaches the parent content-box main max gets `flex_shrink = 1.0`
//! (the GROW-FILL override designed for width-INDEPENDENT spacer/container
//! fills). A width-filling reflowable Text trips this — its pre-measured width
//! is `clamp(max_intrinsic_width, .., content_max) == content_max` (measure.rs:178)
//! — so it becomes main-axis-shrinkable. The flex bridge gives it NO MeasureCtx
//! (`flex_grid_measure` returns ZERO, layout_ctx.rs:691-692), so there is no
//! content floor to stop the shrink, and the cross-axis height stays frozen at
//! `Length(intrinsic.height)` (layout_ctx.rs:90-94). `layout_subtree_at_known_rect`
//! commits the shrunk rect verbatim without re-measuring (runtime.rs:8058-8116).
//! `Text::paint` then reflows at the shrunk width -> taller paragraph -> spill.
//!
//! WHY IT IS RED NOW: in a 300px Row, a long Text pre-measures to (300, 4 lines
//! = 64px); the override flips its shrink to 1.0; Text(300)+gap(8)+button(112) =
//! 420 > 300, so Taffy shrinks ONLY the Text to ~180px; its reserved height
//! stays 64px (4 lines). But the paragraph painted at 180px needs 6 lines (96px).
//! LEG 1: reserved 64 < needed 96. LEG 2: ink reaches ~row 95 vs reserved bottom 64.
//!
//! AP#18 REVERT NOTE — THE SINGLE GENUINE GREENING PATH (greened at Phase 4.15
//! card P4.15.13, the driver swap; INDEX registry expected-card = P4.15.13).
//! This witness greens when, and ONLY when, the connected-tree re-measure lands:
//! `Runtime::layout` solves ONE connected per-window tree per pass in which the
//! Text leaf carries a real measure context (P4.15.6), so it is RE-SHAPED at the
//! RESOLVED post-shrink width during the solve; the single bounds-commit walk
//! then writes a reserved height EQUAL to the painted height at that resolved
//! width. That makes LEG 1 (reserved >= needed) and LEG 1b (reserved <= needed,
//! the exactness upper bound below) both GREEN and the painted ink stay within
//! the reserved rect (LEG 2). Reverting P4.15.13's driver swap re-redds all
//! three legs (AP#18 revert-replay).
//!
//! FIX-A FORECLOSURE NOTE (do not be railroaded). An earlier banner listed a
//! second "fix A": gating the `fills_parent_main` GROW-FILL override on
//! `!is_reflowable` so a reflowable Text keeps `flex_shrink = 0.0`. That clause
//! was FALSE — fix A CANNOT green this witness. Preventing the shrink trips this
//! witness's OWN trip premise (`:332`, `resolved width not below pre-measure
//! width`) BEFORE LEG 1/LEG 1b/LEG 2 ever run, so the test goes RED via its
//! non-vacuity guard, not green. The §3.1 controlled experiment proved this
//! empirically (`docs/build/phase4.13/proper-taffy-migration.md` §3.1:59-63): the
//! `!is_reflowable` gate reddened the witness through the trip premise. The trip
//! premise is CORRECT (a Row that overflows on the main axis like two intrinsic
//! leaves is a legitimate but DIFFERENT behavior — not this witness's defect);
//! the banner was wrong. A `!is_reflowable` gate, if ever wanted, is a separate
//! card's behavior, NOT a greening path for this re-wrap-spill witness.
//!
//! BAND-AID-IMMUNE: the witness does NOT assert a fixed line count or a fixed
//! width — it asserts the relation `reserved_height >= needed_height_at(resolved_width)`
//! (LEG 1, lower bound), `reserved_height <= needed_height_at(resolved_width)`
//! (LEG 1b, upper bound — the EXACTNESS leg added at P4.15.16) and
//! `lowest_inked_row <= reserved_bottom` (LEG 2), each derived live from the
//! production-resolved width. A trivial tweak cannot satisfy them without
//! actually reconciling reserved-vs-painted: padding the reserved height by a
//! constant now fails LEG 1b directly (the §3.1 +64px over-reservation band-aid
//! makes `reserved > needed + EPS` — caught HERE, in this witness's shrunk-Row
//! fixture, no longer only by the suite-level `inv_p413_text_ink_subset_bounds`
//! in ITS single-Text-Column fixture); widening either LEG tolerance cannot
//! bridge a full ~16px line without admitting a genuine overflow (both bounds
//! tolerate only sub-line `HEIGHT_EPS` slack); LEG 2 reads ACTUAL glyph ink,
//! immune to any geometry-only fudge. A non-vacuity premise leg additionally
//! proves the shrink is the cause: the paragraph needs MORE lines at the
//! resolved width than at the pre-measure (un-shrunk) width.
//!
//! With LEG 1b the §3.1 constant-over-reservation hole is closed IN-WITNESS: the
//! reserved height is pinned to the shaping oracle from BOTH sides (LEG 1 lower +
//! LEG 1b upper), so this witness is now self-sufficient against the
//! over-reservation band-aid — it no longer depends on the wider suite for that
//! protection.
//!
//! NON-VACUOUS: a CORRECT implementation (Text not made main-shrinkable / height
//! re-measured at resolved width) is GREEN here — the reserved height would equal
//! the painted height and no ink would fall below the rect. The test also
//! asserts its own trip premise (the Row actually shrank the Text below the
//! 4->5 line wrap boundary AND the anchors separate) and INCONCLUSIVE-skips on a
//! font-less host where no glyph ink renders, so it never greens vacuously.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It was committed un-ignored
//! per AP#15 and was RED until the SINGLE genuine greening path — the P4.15.13
//! driver swap's connected-tree re-measure (see the AP#18 REVERT NOTE above) —
//! landed, flipping it GREEN. The defect SITE it pinned is still
//! `layout_ctx.rs:515-525` (the GROW-FILL override); the greening EVENT is
//! P4.15.13, not a `layout_ctx.rs` edit. Reverting P4.15.13 must re-redden it
//! (AP#18 revert-replay). This card (P4.15.16) HARDENS it with the LEG 1b
//! exactness upper bound; do NOT weaken any leg.

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY, so
// the Skia raster surface + real glyph rasterization are always available to
// this crate's tests (matching `redx_p413_paint-measure-fontsize-mismatch.rs`
// and `inv_p413_text_align_pixel_centroid.rs`). A font-less host is handled at
// RUNTIME via the INCONCLUSIVE-skip below.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{button, row, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Explicit font size on the Text — neutralizes the HEADLINE defect #1
/// (paint-measure font-size mismatch, text.rs:450): with an explicit
/// `.font_size`, BOTH measure and paint resolve `self.font_size.unwrap_or(..)`
/// to this same value, so the only divergence under test is the Row-shrink
/// re-wrap, not the font-size literal.
const FONT_SIZE: f32 = 16.0;

/// A width-filling sentence long enough to wrap to several lines at the Row
/// content width, and whose line count GROWS as the box width shrinks (4 lines
/// at ~300px, 6 lines at ~180px — see the proptest-missed wrap boundary).
const LONG: &str = "The quick brown fox jumps over the lazy dog near the riverbank \
at dawn while the sleepy farmer watches quietly from his porch";

/// Fixed-width sibling whose intrinsic width is large enough that
/// Text(pre-measure) + gap + Button exceeds the Row width — forcing Taffy to
/// shrink the (defect-made-shrinkable) Text well past the 4->5->6 line wrap
/// boundary.
const BUTTON_LABEL: &str = "Continue Now";

/// Row geometry.
const WINDOW_W: f32 = 300.0;
const WINDOW_H: f32 = 600.0;
const ROW_GAP: f32 = 8.0;

/// Pixel surface for the paint-spill leg — taller than the reserved rect so a
/// spilling paragraph's overflow rows are observable rather than clipped at the
/// surface edge.
const SURFACE_W: i32 = 320;
const SURFACE_H: i32 = 240;
const BG: u8 = 255;
const INK_DELTA: u8 = 40;

/// Sub-line slack for LEG 1: allow up to half a line of rounding noise but no
/// more (a genuine extra line is a full ~16px, far above this).
const HEIGHT_EPS: f32 = 4.0;

/// Shape `content` at `width` through the EXACT engine + plain style
/// `Text::build_paragraph` uses for a plain/explicit-size Text (text.rs:450,458),
/// returning `(intrinsic_size().height, line_count)`. This is the height the
/// painted paragraph genuinely needs at `width`.
fn paint_shape(content: &str, width: f32) -> (f32, usize) {
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    let p =
        TextLayoutEngine::new().layout(content, &style, width, openapp_geo::LayoutDirection::Ltr);
    (p.intrinsic_size().height, p.line_count())
}

/// Lowest inked row index of the Text leaf rendered through its REAL
/// `Renderable::paint` at exactly `bounds` (origin at surface 0,0). `None` on a
/// font-less host. Also returns the inked-pixel count for non-vacuity.
fn lowest_inked_row_painting_text(bounds: Rect) -> (Option<i32>, u64) {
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
    // The SAME widget the Row held: a plain Text with the explicit font size.
    let leaf = text(LONG).font_size(FONT_SIZE);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(0x4513_2300).unwrap());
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
    let lowest = if ink_pixels > 0 { Some(max_y) } else { None };
    (lowest, ink_pixels)
}

/// INTENTIONAL RED — a width-filling Text in a shrunk Row must reserve enough
/// height for the lines it re-wraps to at its PAINTED (shrunk) width, and its
/// painted ink must stay within the reserved rect. See the module banner for
/// the defect site (layout_ctx.rs:515-525) and the AP#18 revert note. DO NOT
/// `#[ignore]`; DO NOT delete.
#[test]
fn shrunk_row_text_reserves_height_for_paint_and_does_not_spill() {
    let (text_rect, premeasure_width) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let t = text(LONG).font_size(FONT_SIZE);
            let b = button(BUTTON_LABEL);
            // sizing-ssot-32: this witness pins the Text leaf's width-resolved
            // HEIGHT reservation (reserved == shaping oracle, both sides — "Do
            // NOT weaken"). The mounting row's cross (height) axis must not
            // stretch the leaf. Pre-S3 the bare `row()` anchored implicitly
            // (default Start); post-S3 the Start opt-out is made EXPLICIT so the
            // leaf keeps its intrinsic height and the over/under-reservation
            // assertion stays byte-identical — an anchor, not a weaken.
            let r = openapp_widget::build_arena::paint_build(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(ROW_GAP)
                    .child(t)
                    .child(b)
            });

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: WINDOW_W,
                height: WINDOW_H,
            });

            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena.get(root_id).expect("row root present");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                2,
                "Row should have 2 children (text, button); got {} ids",
                child_ids.len()
            );

            let bounds = runtime.bounds_for_test_support();
            let text_rect = bounds
                .get(child_ids[0])
                .expect("Text child bounds present in production layout-to-bounds walk");

            // Pre-measure width: the Text leaf pre-measured to its
            // `max_intrinsic_width` clamped to the Row content box
            // (`WINDOW_W - padding == WINDOW_W`, no padding here). That is the
            // width whose wrapped height the reserved rect was FROZEN at.
            (text_rect, WINDOW_W)
        })
    });

    // The height the painted paragraph genuinely needs at the RESOLVED (shrunk)
    // width that `Text::paint` will shape at (`paint_width = bounds.size.width`).
    let (needed_h, needed_lines) = paint_shape(LONG, text_rect.size.width);
    // The height at the PRE-MEASURE (un-shrunk) width — what the reserved rect
    // was frozen at.
    let (_premeasure_h, premeasure_lines) = paint_shape(LONG, premeasure_width);

    // ── Trip premise (non-vacuity): the Row actually SHRANK the Text below the
    //    width whose wrap height it reserved, pushing it to MORE lines. If the
    //    Text did not shrink across a wrap boundary, this configuration no
    //    longer exercises the defect and the witness is invalid — re-derive the
    //    string / button width against the live wrap boundary. ────────────────
    assert!(
        text_rect.size.width < premeasure_width - 1.0,
        "trip premise: the Row did not shrink the Text \
         (resolved width {:.1} not below pre-measure width {:.1}); \
         this config no longer exercises defects #2/#3 — widen BUTTON_LABEL or \
         re-tune LONG against the live wrap boundary.",
        text_rect.size.width,
        premeasure_width
    );
    if needed_lines == 0 || premeasure_lines == 0 {
        eprintln!(
            "INCONCLUSIVE: font-less host — paragraph reports 0 lines \
             (needed_lines={needed_lines}, premeasure_lines={premeasure_lines}); \
             cannot witness the re-wrap spill. Skipping."
        );
        return;
    }
    assert!(
        needed_lines > premeasure_lines,
        "trip premise: shrinking the Text from {:.1}px ({} lines) to {:.1}px did NOT \
         add a wrap line ({} lines) — the chosen string/width no longer straddles a \
         wrap boundary, so the spill cannot occur. Re-tune LONG/BUTTON_LABEL.",
        premeasure_width,
        premeasure_lines,
        text_rect.size.width,
        needed_lines
    );

    // ── LEG 1 — RESERVED-VS-NEEDED HEIGHT (geometry oracle, lower bound) ────
    // The reserved rect must hold the paragraph at the width it is PAINTED at.
    assert!(
        text_rect.size.height + HEIGHT_EPS >= needed_h,
        "ROW-SHRINK REWRAP SPILL (defects #2/#3, layout_ctx.rs:515-525): the Text's \
         reserved rect is {reserved_h:.1}px tall ({premeasure_lines} lines, frozen at \
         the {premeasure_width:.1}px pre-measure width), but `Text::paint` shapes at \
         `paint_width = bounds.size.width` = the RESOLVED {resolved_w:.1}px, where the \
         paragraph needs {needed_h:.1}px ({needed_lines} lines). The GROW-FILL override \
         flipped the width-filling Text's `flex_shrink` to 1.0 so Taffy shrank its width \
         while freezing its height; the {extra:.1}px of extra line(s) spill below the \
         reserved rect and over-print the widget beneath the Row. Greens ONLY via the \
         P4.15.13 connected-tree re-measure at the resolved width (see banner); reverting \
         P4.15.13 re-reddens this leg (AP#18).",
        reserved_h = text_rect.size.height,
        resolved_w = text_rect.size.width,
        extra = (needed_h - text_rect.size.height).max(0.0),
    );

    // ── LEG 1b — RESERVED-VS-ORACLE EXACTNESS (upper bound; closes the §3.1 ──
    //    constant-over-reservation hole) ──────────────────────────────────────
    // The reserved rect must not be TALLER than the paragraph genuinely needs at
    // the width it is PAINTED at. LEG 1 above is the lower bound (reserved >=
    // needed); this is the upper bound (reserved <= needed + EPS). Together they
    // pin reserved height to the shaping oracle from BOTH sides, so a constant
    // height over-reservation (the §3.1 +64px band-aid in `Text::layout`) fails
    // HERE even though it satisfies the one-sided LEG 1.
    // `inv_p413_text_ink_subset_bounds`'s strict bottom-equality only fences this
    // in its single-Text-Column fixture; this leg fences the shrunk-Row case.
    // The upper bound is derived LIVE from the production-resolved width (not a
    // constant), so a fixed-pad over-reservation that scales the wrong way fails
    // it; the shared sub-line `HEIGHT_EPS` absorbs only rounding noise (a genuine
    // extra line is ~16px, far above EPS).
    assert!(
        text_rect.size.height <= needed_h + HEIGHT_EPS,
        "ROW-SHRINK OVER-RESERVATION (defects #2/#3 exactness, §3.1 hole): the Text's \
         reserved rect is {reserved_h:.1}px tall but the paragraph painted at the resolved \
         {resolved_w:.1}px needs only {needed_h:.1}px — {over:.1}px of EXCESS reserved \
         height. A correct connected-tree re-measure (P4.15.13) makes reserved == needed; a \
         constant over-reservation band-aid (the §3.1 +64px in Text::layout) is caught here \
         even though it satisfies the one-sided LEG 1. Reserved height must track the \
         shaping oracle from BOTH sides (LEG 1 lower bound + this upper bound). Do NOT \
         weaken.",
        reserved_h = text_rect.size.height,
        resolved_w = text_rect.size.width,
        over = (text_rect.size.height - needed_h).max(0.0),
    );

    // ── LEG 2 — PAINTED-PIXEL SPILL ────────────────────────────────────────
    // Render the same Text leaf at its resolved reserved rect and confirm no
    // glyph ink falls below the reserved bottom.
    let reserved_bottom = text_rect.size.height; // origin.y == 0 in the paint surface
    let paint_bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: text_rect.size,
    };
    let (lowest_row, ink_pixels) = on_main(move || lowest_inked_row_painting_text(paint_bounds));

    let Some(lowest) = lowest_row else {
        eprintln!(
            "INCONCLUSIVE: font-less host — no glyph ink rendered (ink_pixels={ink_pixels}); \
             cannot witness the painted spill. LEG 1 already failed RED for the right reason."
        );
        return;
    };
    // Non-vacuity: enough ink to trust the row scan.
    assert!(
        ink_pixels >= 64,
        "non-vacuity: too few inked pixels ({ink_pixels}) to trust the painted spill scan"
    );

    assert!(
        (lowest as f32) <= reserved_bottom + HEIGHT_EPS,
        "ROW-SHRINK REWRAP SPILL (defects #2/#3, layout_ctx.rs:515-525): the Text's painted \
         glyph ink reaches row {lowest} but its reserved rect bottom is {reserved_bottom:.1}px \
         — {spill}px of ink spill BELOW the reserved rect. `paint_subtree` enforces no \
         per-widget clip (runtime.rs:8166-8167), so this ink over-prints whatever sits \
         beneath the Row. The Text was shrunk to {resolved_w:.1}px (re-wrapping to \
         {needed_lines} lines) while its reserved height stayed frozen at \
         {reserved_h:.1}px ({premeasure_lines} lines). Greens ONLY via the P4.15.13 \
         connected-tree re-measure at the resolved width (see banner); reverting P4.15.13 \
         re-reddens this leg (AP#18).",
        spill = ((lowest as f32) - reserved_bottom).max(0.0),
        resolved_w = text_rect.size.width,
        reserved_h = text_rect.size.height,
    );
}

use crate::prepared_body_fixture;
