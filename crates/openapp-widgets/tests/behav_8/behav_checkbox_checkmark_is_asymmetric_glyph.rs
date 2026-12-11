//! **Card C1 — the Checkbox checked state must paint a REAL CHECKMARK.**
//!
//! w4-05 re-point: the canonical Check image replaces the handwritten path.
//! These real-pixel asymmetry, coverage and state-distance thresholds are unchanged.
//!
//! # The defect this pins
//!
//! `checkbox.rs` painted the checked "tick" as a **centered filled rounded
//! square** inset `GLYPH_INSET_FRAC` on all four sides of the accent box.
//! That glyph is point-symmetric about the box center, so:
//!
//! - it carries **no checkmark reading at all** — a filled square in the
//!   glyph color over an accent fill is indistinguishable from "a slightly
//!   thicker border" at real control sizes (the Cadence dogfood finding C1:
//!   *"the checkbox glyph reads unchecked"*), and
//! - checked vs unchecked differ only in the *thickness* of the surviving
//!   accent frame.
//!
//! A real checkmark is **ASYMMETRIC**: a short arm descending into the
//! bottom-left, a vertex low in the box, and a long arm RISING to the
//! **top-right** — the rising arm terminates HIGHER than the short arm's
//! start. That asymmetry is the whole visual signal, and it is exactly what
//! a centered square lacks.
//!
//! # What is load-bearing (and why it cannot be band-aided)
//!
//! Every assertion runs against **real Skia rendered pixels** (`read_rgba`
//! over a raster surface) — no source grep, no MockPainter call-shape
//! inspection, no `d > 0` whole-buffer smoke.
//!
//! 1. **`checkmark_glyph_is_top_right_asymmetric` (LOAD-BEARING).**
//!    Locate the accent box as the bbox of ACCENT-FILL pixels, split it into
//!    quadrants, and count near-white GLYPH pixels per quadrant inside a
//!    corner-safe interior. The rising arm puts glyph ink in the TOP-RIGHT
//!    quadrant and essentially none in the TOP-LEFT:
//!    `tr_glyph >= 3 * max(tl_glyph, 1)`.
//!    At HEAD the centered square gives `tl ~= tr` -> RED.
//!    Companion arms in the same test forbid the two cheap band-aids:
//!    - the glyph must ALSO reach the BOTTOM-LEFT (a lone top-right blob is
//!      not a checkmark — the descending short arm must exist), and
//!    - the glyph must be a **STROKE, not a fill**: its coverage of the box
//!      interior stays under `MAX_STROKE_COVERAGE`. A filled square (HEAD)
//!      or any "shift the square right" band-aid blows through that.
//! 2. **`checked_glyph_mask_differs_from_unchecked_and_indeterminate`
//!    (REINFORCEMENT).** The checked glyph MASK (the set of near-white
//!    interior pixels) must differ from the unchecked mask and from the
//!    indeterminate-dash mask by a symmetric-difference pixel threshold, so
//!    the three states stay mutually distinguishable at the pixel level.
//!
//! # AP#18 revert
//!
//! Replace the canonical Check artwork in `checkbox.rs::paint` with
//! the centered filled square -> test (1) RE-REDs on the quadrant asymmetry
//! AND on the stroke-coverage arm.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{checkbox, Checkbox};

#[allow(unused_imports)]
use crate::common;
use common::focus_ring::{read_rgba, Frame};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

fn prime_prefs() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
}

// ─── Raster harness (mirrors `p4_9_2_controls_goldens.rs::render_control`) ──

const SURFACE_W: i32 = 220;
const SURFACE_H: i32 = 40;
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// The x-limit of the dark-pixel scan: the accent box lives at
/// `bounds.x + 3 .. + box_side` (box_side = 14 * 1.2 = 16.8 under
/// `ComputedStyle::root_default`), so `x < 24` contains the whole box and
/// nothing else. The label is empty in this witness anyway; the clamp is
/// belt-and-braces so a future label draw can never widen the box bbox.
const BOX_SCAN_X_LIMIT: i32 = 24;

/// An ACCENT-FILL pixel: the checked/indeterminate box fill is the theme's
/// BRAND accent role, `Theme::light().primary` (system blue — `PaintCtx::new`'s
/// app theme), NOT the cascaded foreground — a checkbox lit with the foreground paints a pure
/// black box on a light theme and a pure white one on a dark theme, which is
/// why the lit state moved onto the accent role.
///
/// Matched by proximity to that role rather than by a "is it dark" threshold,
/// so the predicate follows the theme instead of pinning one hue. The tight
/// tolerance also excludes anti-aliased edge pixels (which blend toward the
/// white backdrop), keeping the bbox to solid fill.
fn is_accent(r: u8, g: u8, b: u8) -> bool {
    let a = Theme::light().primary;
    let near = |p: u8, q: u8| (p as i32 - q as i32).abs() <= 40;
    near(r, a.r()) && near(g, a.g()) && near(b, a.b())
}

/// A near-white GLYPH pixel: the tick/dash/hollow-interior color is the
/// accent's paired ink, `Theme::light().on_primary` = white.
/// Requires ~70%+ glyph coverage of the pixel, so anti-aliased fringes do not
/// inflate the counts.
fn is_glyph(r: u8, g: u8, b: u8) -> bool {
    r > 180 && g > 180 && b > 180
}

fn px(frame: &Frame, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y * frame.width + x) * 4) as usize;
    (frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2])
}

/// Render a checkbox in one state into a fresh white-cleared raster surface.
fn render(build: impl FnOnce() -> Checkbox) -> skia_safe::Surface {
    render_with_geometry(build).0
}
fn render_with_geometry(
    build: impl FnOnce() -> Checkbox,
) -> (
    skia_safe::Surface,
    (openapp_geo::space::Rect<openapp_geo::space::Committed>, f32),
) {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(BOUNDS, &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
    let theme = openapp_style::Theme::light();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, 0); // seed sidecar entry
    let mut text_observation = openapp_paint::test_support::MockPainter::new();
    let mut recorder =
        openapp_paint::test_support::scene::SceneRecorder::new(&mut painter, &mut text_observation);
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut recorder,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        build().paint(&mut ctx, BOUNDS);
    }
    let (_, _, scene) = recorder.finish();
    let (rect, radius, _) = scene
        .rounded_fill_inputs()
        .next()
        .expect("the box's actual outer fill must exist");
    (
        drain_test_painter(painter).expect("test-mode painter must yield surface"),
        (rect, radius),
    )
}

/// Any pixel belonging to the control's BOX CHROME rather than to the white
/// backdrop — the accent fill when the box is lit, the subdued outline frame
/// when it is not. Used to bound the box in EVERY state, so the three states'
/// geometry stays comparable even though only the lit ones carry accent ink.
fn is_box_chrome(r: u8, g: u8, b: u8) -> bool {
    r < 200 || g < 200 || b < 200
}

/// The bbox of the control's box chrome within the box scan column:
/// `(min_x, min_y, max_x, max_y)`.
fn accent_box_bbox(frame: &Frame) -> (i32, i32, i32, i32) {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for y in 0..frame.height {
        for x in 0..frame.width.min(BOX_SCAN_X_LIMIT) {
            let (r, g, b) = px(frame, x, y);
            if is_box_chrome(r, g, b) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(
        min_x <= max_x && min_y <= max_y,
        "C1 witness: found NO box-chrome pixels — the checkbox box did not \
         render, so the glyph witness cannot run."
    );
    (min_x, min_y, max_x, max_y)
}

/// How many pixels inside `bbox` carry the cascaded ACCENT role. Pins the lit
/// fill to the brand role rather than to the foreground: a checkbox lit with
/// the foreground paints a pure black box on a light theme and a pure white
/// one on a dark theme — chrome that belongs to neither mode.
fn accent_pixel_count(frame: &Frame, bbox: (i32, i32, i32, i32)) -> usize {
    let (min_x, min_y, max_x, max_y) = bbox;
    let mut n = 0;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let (r, g, b) = px(frame, x, y);
            if is_accent(r, g, b) {
                n += 1;
            }
        }
    }
    n
}

/// The corner-safe interior of the accent box: the bbox inset 15% of its
/// side on every edge. The inset excludes the rounded-corner backdrop
/// (which is white and would otherwise register as glyph ink) while still
/// containing every part of a real checkmark polyline.
fn interior(bbox: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (min_x, min_y, max_x, max_y) = bbox;
    let w = (max_x - min_x + 1) as f32;
    let h = (max_y - min_y + 1) as f32;
    let ix = (w * 0.15).round() as i32;
    let iy = (h * 0.15).round() as i32;
    (min_x + ix, min_y + iy, max_x - ix, max_y - iy)
}

/// The glyph mask over the box interior, as a `Vec<bool>` in row-major
/// order plus the interior's dimensions.
fn glyph_mask(frame: &Frame, bbox: (i32, i32, i32, i32)) -> (Vec<bool>, i32, i32, i32, i32) {
    let (x0, y0, x1, y1) = interior(bbox);
    let mut mask = Vec::with_capacity(((x1 - x0 + 1) * (y1 - y0 + 1)).max(0) as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (r, g, b) = px(frame, x, y);
            mask.push(is_glyph(r, g, b));
        }
    }
    (mask, x0, y0, x1, y1)
}

/// Near-white glyph pixel counts per box quadrant, restricted to the
/// corner-safe interior: `(tl, tr, bl, br, total, interior_area)`.
fn glyph_quadrants(frame: &Frame, bbox: (i32, i32, i32, i32)) -> (u32, u32, u32, u32, u32, u32) {
    let (min_x, min_y, max_x, max_y) = bbox;
    let mid_x = (min_x + max_x) as f32 / 2.0;
    let mid_y = (min_y + max_y) as f32 / 2.0;
    let (x0, y0, x1, y1) = interior(bbox);
    let (mut tl, mut tr, mut bl, mut br) = (0u32, 0u32, 0u32, 0u32);
    let mut area = 0u32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            area += 1;
            let (r, g, b) = px(frame, x, y);
            if !is_glyph(r, g, b) {
                continue;
            }
            let left = (x as f32) < mid_x;
            let top = (y as f32) < mid_y;
            match (left, top) {
                (true, true) => tl += 1,
                (false, true) => tr += 1,
                (true, false) => bl += 1,
                (false, false) => br += 1,
            }
        }
    }
    (tl, tr, bl, br, tl + tr + bl + br, area)
}

/// A stroked glyph covers only a modest fraction of the box interior. A
/// FILLED square glyph (HEAD) covers well over half. 0.45 sits between the
/// two with margin on both sides.
const MAX_STROKE_COVERAGE: f32 = 0.45;

// ════════════════════════════════════════════════════════════════════════
// (1) LOAD-BEARING — the checked glyph is an asymmetric, stroked checkmark
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=C1×Checkbox; kind=ship-gate; mechanism=Checkbox::paint checked arm paints canonical Check artwork whose rising arm ends in the TOP-RIGHT quadrant — rendered-pixel quadrant histogram over a real Skia raster. AP#18: restore the centered filled rounded square → tl≈tr and coverage>45% → RED.
#[test]
fn checkmark_glyph_is_top_right_asymmetric() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut checked = render(|| checkbox("", Signal::new(true)));
            let f = read_rgba(&mut checked);
            let bbox = accent_box_bbox(&f);
            let (tl, tr, bl, br, total, area) = glyph_quadrants(&f, bbox);

            // ── The asymmetry that IS the checkmark: the long arm rises into
            // the top-right; the top-left stays essentially empty.
            assert!(
                tr >= 3 * tl.max(1),
                "C1 (checkbox checkmark): the checked glyph is NOT a checkmark. \
                 Top-right glyph pixels = {tr}, top-left = {tl} (floor: tr >= 3 * \
                 max(tl,1) = {}). A real checkmark's long arm RISES to the \
                 top-right and leaves the top-left empty; a centered filled \
                 square (the HEAD glyph) is point-symmetric, so tl ≈ tr. \
                 Quadrants tl/tr/bl/br = {tl}/{tr}/{bl}/{br}, box bbox = {bbox:?}. \
                 Rendered-Skia-pixel witness — not a source grep, not a paint-call \
                 shape check.",
                3 * tl.max(1),
            );

            // ── Band-aid guard A: a lone top-right blob is not a checkmark —
            // the DESCENDING short arm must put ink in the bottom-left.
            assert!(
                bl >= 3,
                "C1 (checkbox checkmark): the glyph carries only {bl} bottom-left \
                 pixels — the checkmark's short DESCENDING arm is missing. A \
                 checkmark is a two-arm polyline (down-right into a low vertex, \
                 then up-right); ink only in the top-right would satisfy the \
                 asymmetry arm without reading as a check. Quadrants \
                 tl/tr/bl/br = {tl}/{tr}/{bl}/{br}."
            );

            // ── Band-aid guard B: the glyph is a STROKE, not a fill. Shifting
            // or shrinking the filled square cannot pass this.
            let coverage = total as f32 / area.max(1) as f32;
            assert!(
                coverage < MAX_STROKE_COVERAGE,
                "C1 (checkbox checkmark): the checked glyph covers {:.1}% of the \
                 box interior ({total} of {area} px; ceiling {:.0}%). That is a \
                 FILLED glyph, not a stroked checkmark polyline — the HEAD \
                 centered square (and any 'move the square' band-aid) lands here.",
                coverage * 100.0,
                MAX_STROKE_COVERAGE * 100.0,
            );

            // ── Sanity: the glyph exists at all (a deleted glyph would trivially
            // satisfy the coverage ceiling).
            assert!(
                total >= 12,
                "C1 (checkbox checkmark): only {total} glyph pixels in the box \
                 interior — no visible checkmark rendered."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// (2) REINFORCEMENT — the three box states stay pixel-distinguishable
// ════════════════════════════════════════════════════════════════════════

/// Symmetric-difference pixel count between two interior glyph masks.
fn mask_symmetric_difference(a: &[bool], b: &[bool]) -> u32 {
    assert_eq!(
        a.len(),
        b.len(),
        "C1 witness: interior masks differ in size — the box geometry moved \
         between states, which this comparison does not model."
    );
    a.iter().zip(b.iter()).filter(|(p, q)| p != q).count() as u32
}

// SEAM-TEST-TAXONOMY: cell=C1×Checkbox; kind=ship-gate; mechanism=checked / unchecked / indeterminate interior glyph MASKS are mutually distinct by symmetric-difference pixel count on a real Skia raster. AP#18: collapse the checked arm onto the unchecked or indeterminate draw → the symmetric difference goes to ~0 → RED.
#[test]
fn checked_glyph_mask_differs_from_unchecked_and_indeterminate() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut checked, geometry_c) =
                render_with_geometry(|| checkbox("", Signal::new(true)));
            let (mut unchecked, geometry_u) =
                render_with_geometry(|| checkbox("", Signal::new(false)));
            let (mut indet, geometry_i) = render_with_geometry(|| {
                checkbox("", Signal::new(openapp_widgets::TriState::Indeterminate))
            });
            // Coverage recipes/contrast can differ at their edges; submitted
            // outer geometry and radius must be exact.
            assert_eq!(
                geometry_c, geometry_u,
                "checked and unchecked declare the same outer box and radius"
            );
            assert_eq!(
                geometry_c, geometry_i,
                "indeterminate declares the same outer box and radius"
            );

            let fc = read_rgba(&mut checked);
            let fu = read_rgba(&mut unchecked);
            let fi = read_rgba(&mut indet);

            let bbox_c = accent_box_bbox(&fc);
            let bbox_u = accent_box_bbox(&fu);
            let bbox_i = accent_box_bbox(&fi);

            // The LIT states carry the brand accent role; the unchecked box is
            // a subdued outline and must NOT flood itself with accent ink.
            let lit = accent_pixel_count(&fc, bbox_c);
            assert!(
                accent_pixel_count(&fi, bbox_i) > 40,
                "indeterminate must also paint the actual accent fill"
            );
            let unlit = accent_pixel_count(&fu, bbox_u);
            assert!(
                lit > 40,
                "C1 (color role): the CHECKED box must be filled with the cascaded \
                 `accent` role; found only {lit} accent-colored pixels. Painting \
                 the lit box with the cascaded FOREGROUND instead makes it pure \
                 black on a light theme and pure white on a dark one."
            );
            assert!(
                unlit * 4 < lit,
                "C1 (color role): the UNCHECKED box must be a hollow outline, not \
                 an accent-filled one; it carries {unlit} accent pixels against \
                 the checked box's {lit}."
            );
            let (mc, ..) = glyph_mask(&fc, bbox_c);
            let (mu, ..) = glyph_mask(&fu, bbox_c);
            let (mi, ..) = glyph_mask(&fi, bbox_c);

            let d_unchecked = mask_symmetric_difference(&mc, &mu);
            assert!(
                d_unchecked >= 40,
                "C1 (checkbox states): the CHECKED interior glyph mask differs from \
                 the UNCHECKED one by only {d_unchecked} pixels (floor 40). Checked \
                 and unchecked must be unmistakable at a glance — the Cadence \
                 dogfood finding was precisely that the checked box 'reads \
                 unchecked'."
            );

            let d_indet = mask_symmetric_difference(&mc, &mi);
            assert!(
                d_indet >= 20,
                "C1 (checkbox states): the CHECKED interior glyph mask differs from \
                 the INDETERMINATE dash mask by only {d_indet} pixels (floor 20). \
                 The checkmark and the mixed-state dash must be distinct glyphs."
            );
        });
    });
}
