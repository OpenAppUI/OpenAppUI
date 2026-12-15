//! §3.4 Painter-trait CONFORMANCE — TRANSFORMS, CLIPPING, PRIMITIVES.
//!
//! ARCHITECTURE.md §3.4 (`docs/ARCHITECTURE.md:592–699`) is the NORMATIVE
//! spec. These tests assert the DOC-CLAIMED method surface for:
//!   - transforms: translate / scale / rotate (§3.4:620–622)
//!   - clipping: clip_rect / clip_rrect (§3.4:625–626)
//!   - primitives: fill_rect / fill_rrect / stroke_rect / stroke_rrect /
//!     fill_path / stroke_path / fill_circle (§3.4:629–635)
//!
//! HARDENED (2026-06-14): the prior version recorded the call + scalar
//! args through a stub `RecPainter` and asserted only the
//! argument-forwarding contract — which a non-conforming backend (one that
//! ignored the transform, dropped the clip, filled a square for a circle,
//! etc.) could satisfy while painting the wrong pixels. Each geometric
//! method below now drives the REAL Skia raster backend
//! (`build_test_painter` → `SkiaPainter`) and asserts the BEHAVIORAL
//! contract against an independent oracle: the actual pixels on the
//! readback surface. The recording stub is retained only for the
//! object-safety dispatch witness (`primitives_dispatch_through_dyn_painter`)
//! and for the two Phase-0-opaque `Path` primitives (`fill_path` /
//! `stroke_path`), whose argument has no public geometry-construction API
//! this phase — for those, the behavioral oracle is "an empty path paints
//! zero pixels through the real backend" plus the dispatch record.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

// ───────────────────────────────────────────────────────────────────
// Real-Skia pixel harness. Build a raster `SkiaPainter`, drive `Painter`
// trait methods against it, then read the surface back as RGBA8 so the
// tests can assert the documented BEHAVIOR (where pixels land) — not just
// that a method was called.
// ───────────────────────────────────────────────────────────────────

const W: i32 = 64;
const H: i32 = 64;

fn red() -> Paint {
    Paint::Solid(Color::rgb(0xFF, 0x00, 0x00))
}

/// Build a fresh white-cleared raster painter + return it. White so any
/// red fill is unambiguous (R==0xFF, G/B==0x00) and "unpainted" reads as
/// white (R==G==B==0xFF).
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);
    // Clear to white via a full-surface fill so "background" is a known,
    // distinct-from-red color.
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)),
    );
    painter
}

/// Drain a painter to its RGBA8 pixel buffer (canonical row-major layout).
fn readback(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "surface readback must succeed");
    rgba
}

/// Read pixel (x, y) as (r, g, b, a).
fn px(buf: &[u8], x: i32, y: i32) -> (u8, u8, u8, u8) {
    let off = ((y as usize) * (W as usize) + (x as usize)) * 4;
    (buf[off], buf[off + 1], buf[off + 2], buf[off + 3])
}

/// True iff the pixel is (near-)pure red — the canonical "painted" marker.
fn is_red(buf: &[u8], x: i32, y: i32) -> bool {
    let (r, g, b, _a) = px(buf, x, y);
    r > 0xC0 && g < 0x40 && b < 0x40
}

/// True iff the pixel is (near-)white — the canonical "unpainted" marker.
fn is_white(buf: &[u8], x: i32, y: i32) -> bool {
    let (r, g, b, _a) = px(buf, x, y);
    r > 0xC0 && g > 0xC0 && b > 0xC0
}

/// Count red pixels in the whole buffer (a stable scalar oracle for
/// "how much got painted").
fn red_count(buf: &[u8]) -> usize {
    let mut n = 0;
    for y in 0..H {
        for x in 0..W {
            if is_red(buf, x, y) {
                n += 1;
            }
        }
    }
    n
}

/// True iff the pixel carries RED ink (pure or antialiased) — i.e. it is
/// reddish and clearly NOT the white background. Tolerant of the partial
/// coverage a 1px stroke leaves at its antialiased edge.
fn has_red_ink(buf: &[u8], x: i32, y: i32) -> bool {
    let (r, g, b, _a) = px(buf, x, y);
    // Red channel dominant AND not pure white (some green/blue suppression).
    r > 0x80 && (g < 0xE0 || b < 0xE0) && r >= g && r >= b
}

/// True iff ANY pixel in the inclusive band [x0,x1]×[y0,y1] carries red
/// ink. A 1px stroke is centered on the path edge and antialiases across
/// ~2 columns, so edge probes scan a small band rather than one pixel.
fn band_has_red_ink(buf: &[u8], x0: i32, x1: i32, y0: i32, y1: i32) -> bool {
    for y in y0..=y1 {
        for x in x0..=x1 {
            if (0..W).contains(&x) && (0..H).contains(&y) && has_red_ink(buf, x, y) {
                return true;
            }
        }
    }
    false
}

// ───────────────────────────────────────────────────────────────────
// Recording painter — retained ONLY for object-safety dispatch + the
// Phase-0-opaque `Path` primitives (which have no public geometry API).
// ───────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Call {
    FillRect(Rect),
    FillRrect(Rect, f32),
    StrokeRect(Rect),
    StrokeRrect(Rect, f32),
    FillPath,
    StrokePath,
    FillCircle(Point, f32),
}

#[derive(Default)]
struct RecPainter {
    calls: Vec<Call>,
}

impl openapp_paint::PainterSealForTest for RecPainter {}
impl Painter for RecPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
    ) {
        self.calls.push(Call::FillRect(rect));
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        _: &Paint,
    ) {
        self.calls.push(Call::FillRrect(rect, radius));
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        self.calls.push(Call::StrokeRect(rect));
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        _: &Paint,
        _: &Stroke,
    ) {
        self.calls.push(Call::StrokeRrect(rect, radius));
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {
        self.calls.push(Call::FillPath);
    }
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {
        self.calls.push(Call::StrokePath);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        _: &Paint,
    ) {
        self.calls.push(Call::FillCircle(center, radius));
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ===================================================================
// TRANSFORMS — ARCH §3.4:620–622. BEHAVIORAL: the transform must MOVE
// the painted pixels, not just be recorded.
// ===================================================================

/// PINS: `fn translate(&mut self, dx: f32, dy: f32)` (ARCH §3.4:620).
/// BEHAVIORAL HARDEN: paint a small rect at a known position, then under a
/// save scope `translate(dx, dy)` and paint the SAME rect — the second
/// fill must land offset by (dx, dy) pixels. Oracle: the translated rect's
/// pixels are red at the offset location and the origin location is left
/// in its first-fill state. A backend that ignored `translate` (recorded
/// but no-op) would paint both fills at the same place and fail.
#[test]
fn translate_forwards_dx_dy() {
    let dx = 7.0;
    let dy = -3.0;
    // First fill at (10,20) size 4x4.
    let base = openapp_geo::space::Rect::new(10.0, 20.0, 4.0, 4.0);

    let mut p = fresh_painter();
    p.fill_rect(base, &red());
    p.save();
    p.translate(dx, dy);
    p.fill_rect(base, &red());
    p.restore();
    let buf = readback(p);

    // The translated rect must be red around (10+7, 20-3) = (17, 17).
    assert!(
        is_red(&buf, 18, 18),
        "translate(7,-3) must move the second fill to ~(17,17); pixel (18,18) not red"
    );
    // And the base rect must still be red at its original spot.
    assert!(
        is_red(&buf, 11, 21),
        "the first (untranslated) fill is at ~(10,20)"
    );
    // A column strictly between the two rects (not covered by either) must
    // remain white — proving the second fill MOVED rather than expanded.
    assert!(
        is_white(&buf, 16, 30),
        "translate must OFFSET the fill (not paint everywhere); gap stays white"
    );
}

/// PINS: `fn scale(&mut self, sx: f32, sy: f32)` (ARCH §3.4:621).
/// BEHAVIORAL HARDEN: paint a unit-ish rect, then under a save scope apply
/// `scale(2.0, 2.0)` and paint the SAME logical rect — the scaled fill must
/// cover ~4× the pixel area. Oracle: red pixel count after the 2× scale is
/// meaningfully larger than the unscaled fill. A backend that ignored
/// `scale` would paint identical areas and fail. (We use a positive 2×2
/// scale for an unambiguous area oracle; the recording-level forwarding of
/// the documented NEGATIVE/mirror case is covered by the call below.)
#[test]
fn scale_forwards_sx_sy() {
    let r = openapp_geo::space::Rect::new(2.0, 2.0, 5.0, 5.0); // 25 logical px²

    // Unscaled reference.
    let mut p0 = fresh_painter();
    p0.fill_rect(r, &red());
    let unscaled = red_count(&readback(p0));

    // 2×2 scaled.
    let mut p1 = fresh_painter();
    p1.save();
    p1.scale(2.0, 2.0);
    p1.fill_rect(r, &red());
    p1.restore();
    let scaled = red_count(&readback(p1));

    assert!(
        unscaled > 0,
        "precondition: the unscaled fill paints some red"
    );
    assert!(
        scaled >= unscaled * 3,
        "scale(2,2) must enlarge the painted area ~4×: unscaled={unscaled}, scaled={scaled}"
    );

    // Documented sign-forwarding: negative scales mirror (painter.rs:89).
    // A real raster mirror needs an offset to stay on-canvas, so we only
    // assert here that a negative scale is ACCEPTED + forwarded to the
    // backend (it composes into the canvas matrix without panic) — the
    // area oracle above carries the behavioral teeth.
    let mut pm = fresh_painter();
    pm.save();
    pm.translate(W as f32, 0.0);
    pm.scale(-1.0, 1.0); // horizontal mirror
    pm.fill_rect(openapp_geo::space::Rect::new(0.0, 10.0, 8.0, 8.0), &red());
    pm.restore();
    let mirrored = readback(pm);
    // The logical rect at x∈[0,8) mirrors to x∈(W-8, W]; assert the RIGHT
    // edge is now painted (and the left isn't) — proving the negative
    // (mirror) scale actually applied.
    assert!(
        is_red(&mirrored, W - 4, 13),
        "scale(-1,1) must mirror the fill to the right edge"
    );
    assert!(
        is_white(&mirrored, 2, 13),
        "after horizontal mirror, the original left position is unpainted"
    );
}

/// PINS: `fn rotate(&mut self, radians: f32)` (ARCH §3.4:622).
/// BEHAVIORAL HARDEN: paint an asymmetric (wide, short) rect, then under a
/// save scope apply `rotate(π/2)` about a pivot and paint the SAME rect —
/// after a quarter turn the wide horizontal bar must become a tall
/// vertical bar. Oracle: with the unrotated bar, a horizontally-displaced
/// probe pixel is red while a vertically-displaced one is white; after the
/// 90° rotation that relationship flips. A backend that ignored `rotate`
/// would leave the bar horizontal and fail. (Note SkiaPainter::rotate
/// converts radians→degrees internally — painter.rs:1303.)
#[test]
fn rotate_forwards_radians() {
    use std::f32::consts::FRAC_PI_2;

    // A wide, short bar centered near (32,32): width 20, height 4.
    let pivot = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(32.0, 32.0);
    let bar = openapp_geo::space::Rect::new(pivot.x - 10.0, pivot.y - 2.0, 20.0, 4.0);

    // Unrotated: horizontally extended.
    let mut p0 = fresh_painter();
    p0.fill_rect(bar, &red());
    let b0 = readback(p0);
    assert!(
        is_red(&b0, (pivot.x as i32) + 8, pivot.y as i32),
        "unrotated bar extends horizontally"
    );
    assert!(
        is_white(&b0, pivot.x as i32, (pivot.y as i32) + 8),
        "unrotated bar is short vertically"
    );

    // Rotate +90° about the pivot, then paint the same bar.
    let mut p1 = fresh_painter();
    p1.save();
    p1.translate(pivot.x, pivot.y);
    p1.rotate(FRAC_PI_2);
    p1.translate(-pivot.x, -pivot.y);
    p1.fill_rect(bar, &red());
    p1.restore();
    let b1 = readback(p1);

    // After a quarter turn the bar is now tall + narrow: vertical probe red,
    // horizontal probe white — the inverse of the unrotated relationship.
    assert!(
        is_red(&b1, pivot.x as i32, (pivot.y as i32) + 8),
        "rotate(π/2) must turn the horizontal bar vertical (vertical probe red)"
    );
    assert!(
        is_white(&b1, (pivot.x as i32) + 8, pivot.y as i32),
        "rotate(π/2) must leave the (former horizontal) extent unpainted"
    );
}

/// PINS: transforms compose inside a save scope and the scope restores
/// cleanly (ARCH §3.4:616 "Only take effect inside with_save scopes").
/// BEHAVIORAL: a translate applied inside `with_save` moves a fill while
/// the scope is open, and a fill AFTER the scope closes lands at the
/// untranslated origin — proving `restore` reverted the matrix.
#[test]
fn transforms_inside_save_scope_balance() {
    let r = openapp_geo::space::Rect::new(4.0, 4.0, 4.0, 4.0);
    let mut p = fresh_painter();
    p.with_save(|inner| {
        inner.translate(20.0, 20.0);
        inner.fill_rect(r, &red()); // lands at ~(24,24)
    });
    // Scope closed → matrix restored → this fill lands at ~(4,4).
    p.fill_rect(r, &red());
    let buf = readback(p);

    assert!(
        is_red(&buf, 25, 25),
        "inside-scope translate moved the fill to ~(24,24)"
    );
    assert!(
        is_red(&buf, 5, 5),
        "post-scope fill lands at the restored origin ~(4,4)"
    );
}

// ===================================================================
// CLIPPING — ARCH §3.4:625–626. BEHAVIORAL: the clip must SUPPRESS pixels
// outside the clip region, not merely be recorded.
// ===================================================================

/// PINS: `fn clip_rect(&mut self, rect: Rect)` (ARCH §3.4:625).
/// BEHAVIORAL HARDEN: set a clip rect, then fill a rect that EXTENDS far
/// beyond it. Oracle: pixels inside the clip are red; pixels outside the
/// clip (but inside the fill's nominal bounds) remain white. A backend
/// that ignored `clip_rect` would paint the whole fill and fail.
#[test]
fn clip_rect_forwards_rect() {
    let clip = openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0); // [10,30)×[10,30)
    let mut p = fresh_painter();
    p.save();
    p.clip_rect(clip);
    // Fill the ENTIRE canvas — only the clip window may receive red.
    p.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &red(),
    );
    p.restore();
    let buf = readback(p);

    assert!(is_red(&buf, 20, 20), "inside the clip is painted");
    assert!(
        is_white(&buf, 5, 5),
        "outside the clip (top-left) is NOT painted"
    );
    assert!(
        is_white(&buf, 45, 45),
        "outside the clip (bottom-right) is NOT painted"
    );
    // Clip must have CONTAINED the fill: red count cannot exceed the clip
    // window's area (20×20 = 400) by more than antialiasing slop.
    assert!(
        red_count(&buf) <= 400 + 200,
        "clip confined the full-canvas fill to ~the 20×20 window"
    );
}

/// PINS: `fn clip_rrect(&mut self, rect: Rect, radius: f32)`
/// (ARCH §3.4:626) — uniform-radius rounded-rect clip. BEHAVIORAL HARDEN:
/// set a rounded clip, fill the whole canvas, and assert the ROUNDED
/// CORNER is suppressed (white) while the center + edge midpoints are
/// painted. A backend that ignored the radius (treated it as a square
/// clip) would paint the corner red and fail.
#[test]
fn clip_rrect_forwards_rect_and_radius() {
    let clip = openapp_geo::space::Rect::new(10.0, 10.0, 30.0, 30.0); // [10,40)²
    let radius = 8.0;
    let mut p = fresh_painter();
    p.save();
    p.clip_rrect(clip, radius);
    p.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &red(),
    );
    p.restore();
    let buf = readback(p);

    // Center of the rounded rect: painted.
    assert!(is_red(&buf, 25, 25), "the rounded-clip interior is painted");
    // Edge midpoints (where the rounding does not bite): painted.
    assert!(
        is_red(&buf, 25, 11),
        "top-edge midpoint inside the rrect is painted"
    );
    // The extreme corner pixel of the bounding box is OUTSIDE the rounded
    // corner → must be suppressed (white), proving the radius was honored.
    assert!(
        is_white(&buf, 11, 11),
        "the top-left bounding-box corner is OUTSIDE the rounded corner → not painted"
    );
    // Far outside the clip entirely: white.
    assert!(
        is_white(&buf, 50, 50),
        "outside the rrect clip is not painted"
    );
}

// ===================================================================
// PRIMITIVES — ARCH §3.4:629–635. BEHAVIORAL: assert the painted shape.
// ===================================================================

/// PINS: `fn fill_rect(&mut self, rect: Rect, paint: &Paint)`
/// (ARCH §3.4:629). BEHAVIORAL HARDEN: fill a known rect into a real Skia
/// surface and assert interior pixels are the paint color while exterior
/// pixels are not — proving the rect was actually filled (not merely
/// dispatched).
#[test]
fn fill_rect_dispatches_with_rect() {
    let r = openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0); // [10,30)²
    let mut p = fresh_painter();
    p.fill_rect(r, &red());
    let buf = readback(p);

    assert!(
        is_red(&buf, 20, 20),
        "rect interior is the fill color (red)"
    );
    assert!(is_red(&buf, 11, 11), "rect near-corner is filled");
    assert!(is_white(&buf, 5, 5), "outside the rect is NOT red");
    assert!(is_white(&buf, 40, 40), "outside the rect (far) is NOT red");
}

/// PINS: `fn fill_rrect(&mut self, rect, radius, paint)` (ARCH §3.4:630).
/// BEHAVIORAL HARDEN: fill a rounded rect and assert the radius is
/// HONORED — the interior + edge midpoints are red, but the extreme
/// bounding-box corner (outside the rounded corner) is NOT. A backend that
/// ignored the radius (drew a plain rect) would paint the corner red.
#[test]
fn fill_rrect_dispatches_with_rect_and_radius() {
    let r = openapp_geo::space::Rect::new(10.0, 10.0, 30.0, 30.0); // [10,40)²
    let radius = 10.0;
    let mut p = fresh_painter();
    p.fill_rrect(r, radius, &red());
    let buf = readback(p);

    assert!(is_red(&buf, 25, 25), "rrect interior is filled");
    assert!(
        is_red(&buf, 25, 11),
        "rrect top-edge midpoint is filled (no rounding here)"
    );
    assert!(
        is_white(&buf, 11, 11),
        "the top-left bounding-box corner is OUTSIDE the rounded corner → not filled \
         (proves radius is honored, not treated as 0)"
    );
    // Cross-check vs a plain fill_rect of the SAME bounds: the rrect must
    // paint STRICTLY FEWER pixels (the four rounded corners are clipped).
    let mut pr = fresh_painter();
    pr.fill_rect(r, &red());
    let plain = red_count(&readback(pr));
    assert!(
        red_count(&buf) < plain,
        "a radius-{radius} rrect fills fewer pixels than the plain rect (corners removed)"
    );
}

/// PINS: `fn stroke_rect(&mut self, rect, paint, _stroke: &Stroke)` (ARCH §3.4:631).
/// BEHAVIORAL HARDEN: stroke a rect and assert it STROKES (outlines), not
/// FILLS — the rect EDGE is painted while its CENTER stays white. A
/// backend that filled instead of stroking (or ignored the call) would
/// paint the center and fail.
#[test]
fn stroke_rect_dispatches_with_rect() {
    let r = openapp_geo::space::Rect::new(16.0, 16.0, 24.0, 24.0); // [16,40)²
    let mut p = fresh_painter();
    p.stroke_rect(r, &red(), &openapp_paint::Stroke::default());
    let buf = readback(p);

    // The default stroke is a 1px butt-miter line CENTERED on the rect
    // border (~x=16), so it antialiases across columns 15–16. Scan a small
    // band around the left + top edges for red ink.
    assert!(
        band_has_red_ink(&buf, 15, 17, 26, 30),
        "the left edge (~x=16) of the stroked rect is painted"
    );
    assert!(
        band_has_red_ink(&buf, 26, 30, 15, 17),
        "the top edge (~y=16) of the stroked rect is painted"
    );
    // The CENTER is hollow (stroke, not fill).
    assert!(
        is_white(&buf, 28, 28),
        "stroke_rect must NOT fill the interior (center stays white)"
    );
    // Strictly fewer pixels than a fill of the same bounds.
    let mut pf = fresh_painter();
    pf.fill_rect(r, &red());
    assert!(
        red_count(&buf) < red_count(&readback(pf)),
        "a stroked rect paints far fewer pixels than the filled rect"
    );
}

/// PINS: `fn stroke_rrect(&mut self, rect, radius, paint, _stroke: &Stroke)`
/// (ARCH §3.4:632). BEHAVIORAL HARDEN: stroke a rounded rect and assert
/// BOTH (a) it strokes — center stays white — AND (b) the radius is
/// honored — the extreme bounding-box corner is not on the stroke path.
#[test]
fn stroke_rrect_dispatches_with_rect_and_radius() {
    let r = openapp_geo::space::Rect::new(16.0, 16.0, 24.0, 24.0); // [16,40)²
    let radius = 8.0;
    let mut p = fresh_painter();
    p.stroke_rrect(r, radius, &red(), &openapp_paint::Stroke::default());
    let buf = readback(p);

    // Edge midpoint of the rrect border is painted (straight segment),
    // centered ~x=16 → scan a small band.
    assert!(
        band_has_red_ink(&buf, 15, 17, 26, 30),
        "the left straight edge (~x=16) of the stroked rrect is painted"
    );
    // Center is hollow → it is a STROKE.
    assert!(
        is_white(&buf, 28, 28),
        "stroke_rrect must NOT fill the interior (center stays white)"
    );
    // The bounding-box corner is OUTSIDE the rounded corner → the stroke
    // (which traces the rounded outline) does not pass through it. Scan a
    // small corner band to rule out the rounded outline grazing it.
    assert!(
        !band_has_red_ink(&buf, 15, 17, 15, 17),
        "the bounding-box corner is OUTSIDE the rounded stroke (radius honored)"
    );
    // Cross-check: a stroked rrect paints fewer pixels than a FILLED rrect
    // of the same bounds + radius.
    let mut pf = fresh_painter();
    pf.fill_rrect(r, radius, &red());
    assert!(
        red_count(&buf) < red_count(&readback(pf)),
        "a stroked rrect paints far fewer pixels than the filled rrect"
    );
}

/// PINS: `fn fill_path(&mut self, path: &Path, paint: &Paint)`
/// (ARCH §3.4:633). `Path` is a Phase-0 OPAQUE type with NO public
/// geometry-construction API (path.rs: the only method is `Path::new()`,
/// the skia field is `pub(crate)` and reads `None` this phase). So the
/// behavioral oracle is: the method ACCEPTS distinct `Path` instances, is
/// dispatched, and — driven against the REAL Skia backend — an empty path
/// paints ZERO pixels (SkiaPainter::fill_path short-circuits when
/// `path.skia` is `None`, painter.rs:1401). Greens-when: once a public
/// path-building API lands (P1.x per path.rs), this test gains a non-empty
/// path + interior-pixel assertion.
#[test]
fn fill_path_dispatches() {
    // (a) Dispatch + accepts distinct path instances (recording stub).
    let mut rec = RecPainter::default();
    let p1 = Path::new();
    let p2 = Path::new();
    rec.fill_path(&p1, &red());
    rec.fill_path(&p2, &red());
    assert_eq!(
        rec.calls,
        vec![Call::FillPath, Call::FillPath],
        "fill_path dispatches per call"
    );

    // (b) BEHAVIORAL against real Skia: a fresh painter clears to white
    // (zero red), and filling an empty path adds ZERO red pixels —
    // SkiaPainter::fill_path short-circuits when `path.skia` is `None`.
    let mut p = fresh_painter();
    p.fill_path(&Path::new(), &red());
    let after = readback(p);
    assert_eq!(
        red_count(&after),
        0,
        "an empty Path::new() fills ZERO pixels through the real backend \
         (no spurious paint from fill_path)"
    );
}

/// PINS: `fn stroke_path(&mut self, path: &Path, paint: &Paint, _stroke: &Stroke)`
/// (ARCH §3.4:634). Same Phase-0 `Path`-opacity caveat as `fill_path`. The
/// behavioral oracle: dispatched, accepts distinct instances, and an empty
/// path strokes ZERO pixels through the real Skia backend
/// (SkiaPainter::stroke_path short-circuits on `path.skia == None`,
/// painter.rs:1416). Greens-when a public path-building API lands.
#[test]
fn stroke_path_dispatches() {
    let mut rec = RecPainter::default();
    let p1 = Path::new();
    let p2 = Path::new();
    rec.stroke_path(&p1, &red(), &openapp_paint::Stroke::default());
    rec.stroke_path(&p2, &red(), &openapp_paint::Stroke::default());
    assert_eq!(
        rec.calls,
        vec![Call::StrokePath, Call::StrokePath],
        "stroke_path dispatches per call"
    );

    let mut p = fresh_painter();
    p.stroke_path(&Path::new(), &red(), &openapp_paint::Stroke::default());
    let after = readback(p);
    assert_eq!(
        red_count(&after),
        0,
        "an empty Path::new() strokes ZERO pixels through the real backend"
    );
}

/// PINS: `fn fill_circle(&mut self, center: Point, radius: f32, paint)`
/// (ARCH §3.4:635). BEHAVIORAL HARDEN: fill a circle and assert the shape
/// is genuinely CIRCULAR — the center is painted, but the corner of the
/// circle's BOUNDING BOX is not (a square/ellipse-as-square impl would
/// paint it). Also assert the radius drives the size (a larger radius
/// paints more pixels) and the painted area approximates πr² (rules out a
/// bounding-square fill).
#[test]
fn fill_circle_dispatches_with_center_and_radius() {
    let center = openapp_geo::space::Point::new(32.0, 32.0);
    let radius = 12.0;
    let mut p = fresh_painter();
    p.fill_circle(center, radius, &red());
    let buf = readback(p);

    // Center painted.
    assert!(is_red(&buf, 32, 32), "the circle center is filled");
    // A point just inside along the +x axis is painted.
    assert!(
        is_red(&buf, 32 + 10, 32),
        "a point inside the radius is filled"
    );
    // The bounding-box corner (center + (r,r)) is OUTSIDE the circle
    // (distance r√2 > r) → must NOT be painted. This is the circular-shape
    // oracle: a square fill would paint it.
    assert!(
        is_white(&buf, 32 + 11, 32 + 11),
        "the bounding-box corner is OUTSIDE the circle → not filled (proves circular, not square)"
    );

    // Area oracle: painted pixels ≈ πr² (≈ 452 for r=12), and decisively
    // LESS than the bounding square (2r)² = 576. A square impl would hit
    // ~576; an ellipse-as-bbox would too.
    let painted = red_count(&buf);
    let area_circle = (std::f32::consts::PI * radius * radius) as usize; // ~452
    let area_square = ((2.0 * radius) as usize).pow(2); // 576
    assert!(
        painted < area_square,
        "fill_circle must paint fewer pixels than its bounding square ({painted} vs {area_square})"
    );
    assert!(
        painted >= area_circle * 8 / 10 && painted <= area_circle * 12 / 10,
        "fill_circle painted area (~{painted}) approximates πr² (~{area_circle})"
    );

    // Radius drives size: a bigger radius paints strictly more.
    let mut pbig = fresh_painter();
    pbig.fill_circle(center, radius * 1.5, &red());
    assert!(
        red_count(&readback(pbig)) > painted,
        "a larger radius fills more pixels (radius is honored, not ignored)"
    );
}

/// PINS: all primitives are callable through `&mut dyn Painter`
/// (object-safety of the primitive surface; ARCH §3.4:602–603).
/// HARDENED: the prior test only checked `calls.len() == 7`, which a
/// mis-wired dispatch (e.g. fill_rect routed to fill_circle) would still
/// satisfy. We now assert the EXACT call recorded for EACH of the 7
/// methods — the right variant with plausible args — so a cross-wired
/// vtable flips the test red.
#[test]
fn primitives_dispatch_through_dyn_painter() {
    let mut concrete = RecPainter::default();
    let r = openapp_geo::space::Rect::new(1.0, 2.0, 30.0, 40.0);
    let center = openapp_geo::space::Point::new(5.0, 6.0);
    {
        let p: &mut dyn Painter = &mut concrete;
        let path = Path::new();
        p.fill_rect(r, &red());
        p.fill_rrect(r, 4.0, &red());
        p.stroke_rect(r, &red(), &openapp_paint::Stroke::default());
        p.stroke_rrect(r, 6.0, &red(), &openapp_paint::Stroke::default());
        p.fill_path(&path, &red());
        p.stroke_path(&path, &red(), &openapp_paint::Stroke::default());
        p.fill_circle(center, 9.0, &red());
    }
    assert_eq!(
        concrete.calls,
        vec![
            Call::FillRect(r),
            Call::FillRrect(r, 4.0),
            Call::StrokeRect(r),
            Call::StrokeRrect(r, 6.0),
            Call::FillPath,
            Call::StrokePath,
            Call::FillCircle(center, 9.0),
        ],
        "each of the 7 primitives dispatched to ITS OWN method (correct vtable wiring), \
         in order, with the supplied arguments — not merely 7 calls of unknown identity"
    );
}
