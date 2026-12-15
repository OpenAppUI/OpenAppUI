//! ARCHITECTURE §3.11 (Popup) — boundary + clamping ROBUSTNESS for
//! [`openapp_widget::resolve_anchor`] / its `clamp_to_viewport` step.
//!
//! Targets the corner cases the example-based suite never reaches:
//!   - NON-ORIGIN viewports (origin.x / origin.y != 0) — the existing
//!     unit tests + ship-gate all use a `(0,0,800,600)` viewport, so the
//!     `viewport.origin` terms in `clamp_to_viewport` / `rect_fits` are
//!     entirely unexercised. A mutation that dropped `viewport.origin.x`
//!     from the clamp would survive every existing test.
//!   - popup LARGER than the viewport (width and/or height) — the
//!     `.max(viewport.origin)` underflow guard in `clamp_to_viewport`.
//!   - target completely OUTSIDE the viewport — flip/clamp must still
//!     produce an on-screen-as-possible rect.
//!   - half-open boundary semantics of `rect_fits_in_viewport`
//!     (rect exactly flush with the right/bottom edge still "fits").
//!
//! Pure geometry — no `Runtime`, runs on the test thread.
//!
//! NAMING: `cov_s3_11_*` per the Stage-2 BREADTH brief.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_widget::{resolve_anchor, PopupAnchor};
use proptest::prelude::*;

// ════════════════════════════════════════════════════════════════════
// (1) NON-ORIGIN VIEWPORT — clamp must respect viewport.origin, not 0.
// ════════════════════════════════════════════════════════════════════

#[test]
fn clamp_respects_nonzero_viewport_origin_left_edge() {
    // Viewport offset to (200, 100). A target near its left edge whose
    // Left placement overflows below viewport.origin.x must clamp to
    // viewport.origin.x = 200, NOT to 0.
    let viewport = Rect::new(200.0, 100.0, 400.0, 300.0); // x:200..600, y:100..400
    let target = Rect::new(210.0, 150.0, 30.0, 20.0);
    let popup = Size {
        width: 100.0,
        height: 50.0,
    };
    // Left preferred: x = 210 - 100 = 110 < 200 → overflow.
    // Right flipped:  x = 210 + 30 = 240, x+w = 340 <= 600 → fits.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::left(),
        target,
        popup,
        viewport,
    );
    assert!(
        r.origin.x >= 200.0 - 1e-3,
        "clamped/flipped origin.x must respect viewport.origin.x=200, got {}",
        r.origin.x
    );
    assert!(
        r.origin.x + r.size.width <= 600.0 + 1e-3,
        "rect must not extend past viewport right edge (x:200..600), got right={}",
        r.origin.x + r.size.width
    );
}

#[test]
fn clamp_respects_nonzero_viewport_origin_when_neither_side_fits() {
    // Non-origin viewport + a popup taller than the viewport forces the
    // "neither fits → clamp" branch. The clamped origin.y must equal
    // viewport.origin.y (not 0).
    let viewport = Rect::new(50.0, 80.0, 300.0, 200.0); // y:80..280, height 200
    let target = Rect::new(100.0, 150.0, 40.0, 20.0);
    let popup = Size {
        width: 60.0,
        height: 400.0, // taller than the 200-tall viewport
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        viewport,
    );
    assert!(
        (r.origin.y - 80.0).abs() < 1e-3,
        "a too-tall popup must clamp origin.y to viewport.origin.y=80, got {}",
        r.origin.y
    );
}

// ════════════════════════════════════════════════════════════════════
// (2) POPUP LARGER THAN VIEWPORT — the .max(origin) underflow guard.
// ════════════════════════════════════════════════════════════════════

#[test]
fn popup_wider_than_viewport_clamps_origin_to_viewport_left() {
    // clamp_to_viewport: max_x = (vp.x + vp.w - rect.w).max(vp.x). When
    // rect.w > vp.w the first term is < vp.x, so .max pins max_x = vp.x,
    // and the origin clamps to vp.x. A `.min` mutation there would give
    // a NEGATIVE max and the clamp would misbehave.
    let viewport = Rect::new(0.0, 0.0, 200.0, 200.0);
    let target = Rect::new(50.0, 50.0, 20.0, 20.0);
    let popup = Size {
        width: 500.0, // wider than viewport
        height: 50.0,
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::right(),
        target,
        popup,
        viewport,
    );
    assert!(
        (r.origin.x - 0.0).abs() < 1e-3,
        "a popup wider than the viewport must clamp origin.x to viewport.origin.x=0, got {}",
        r.origin.x
    );
}

#[test]
fn popup_taller_than_viewport_clamps_origin_to_viewport_top() {
    let viewport = Rect::new(0.0, 0.0, 200.0, 200.0);
    let target = Rect::new(50.0, 50.0, 20.0, 20.0);
    let popup = Size {
        width: 50.0,
        height: 500.0, // taller than viewport
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        viewport,
    );
    assert!(
        (r.origin.y - 0.0).abs() < 1e-3,
        "a popup taller than the viewport must clamp origin.y to viewport.origin.y=0, got {}",
        r.origin.y
    );
}

// ════════════════════════════════════════════════════════════════════
// (3) HALF-OPEN BOUNDARY SEMANTICS of rect_fits_in_viewport.
//     A rect flush with the right/bottom edge (origin+size == vp edge)
//     still "fits" (<= comparison), so it is returned VERBATIM — no flip.
// ════════════════════════════════════════════════════════════════════

#[test]
fn rect_flush_with_right_and_bottom_edge_still_fits_no_flip() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    // Target whose Below placement lands the popup exactly flush with the
    // bottom edge: target.bottom = 500, popup.height = 100 → bottom = 600.
    let target = Rect::new(700.0, 470.0, 100.0, 30.0); // bottom = 500, right = 800
    let popup = Size {
        width: 100.0,
        height: 100.0,
    };
    // Below: origin = (700, 500); rect = (700,500)..(800,600) — exactly
    // flush on right (800) and bottom (600). The <= check must accept it.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(700.0, 500.0),
        "a rect flush with the right/bottom edge fits (half-open <=) and must NOT flip/clamp"
    );
}

#[test]
fn rect_flush_with_left_and_top_edge_still_fits() {
    let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
    // Above placement landing the popup exactly at the top edge (y=0).
    let target = Rect::new(0.0, 100.0, 50.0, 30.0); // top = 100, left = 0
    let popup = Size {
        width: 50.0,
        height: 100.0,
    };
    // Above: origin = (0, 100 - 100) = (0, 0) — flush at left (0) + top (0).
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::above(),
        target,
        popup,
        viewport,
    );
    assert_eq!(
        r.origin,
        Point::new(0.0, 0.0),
        "a rect flush with the left/top edge (origin == viewport.origin) fits and must not flip"
    );
}

// ════════════════════════════════════════════════════════════════════
// (4) TARGET ENTIRELY OUTSIDE THE VIEWPORT — flip/clamp still works.
// ════════════════════════════════════════════════════════════════════

#[test]
fn target_above_viewport_still_produces_on_screen_rect() {
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    // Target far ABOVE the viewport (negative y).
    let target = Rect::new(100.0, -500.0, 40.0, 20.0);
    let popup = Size {
        width: 80.0,
        height: 60.0,
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        viewport,
    );
    // Whatever the flip/clamp does, the result must be inside the viewport
    // because the popup fits (80x60 < 400x300).
    assert!(
        r.origin.x >= -1e-3
            && r.origin.y >= -1e-3
            && r.origin.x + r.size.width <= 400.0 + 1e-3
            && r.origin.y + r.size.height <= 300.0 + 1e-3,
        "an off-screen target must still yield an on-screen fittable popup, got {:?}",
        r
    );
}

#[test]
fn at_point_far_outside_viewport_clamps_inside() {
    // AtPoint with a point way past the bottom-right; clamp (no flip,
    // AtPoint has no opposite) must pull it back inside.
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let popup = Size {
        width: 100.0,
        height: 50.0,
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::AtPoint(Point::new(9999.0, 9999.0)),
        Rect::default(),
        popup,
        viewport,
    );
    // Clamp: max_x = 400-100 = 300; max_y = 300-50 = 250.
    assert_eq!(
        r.origin,
        Point::new(300.0, 250.0),
        "AtPoint far past bottom-right must clamp to (vp.w - pw, vp.h - ph)"
    );
}

// ════════════════════════════════════════════════════════════════════
// (5) PROPERTY — clamp containment + finiteness on RANDOM viewports.
// ════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, Debug)]
enum Dir {
    Below,
    Above,
    Left,
    Right,
    AtPoint,
}

fn dir_strategy() -> impl Strategy<Value = Dir> {
    prop_oneof![
        Just(Dir::Below),
        Just(Dir::Above),
        Just(Dir::Left),
        Just(Dir::Right),
        Just(Dir::AtPoint),
    ]
}

fn make_anchor(dir: Dir, off: Point, at: Point) -> PopupAnchor {
    match dir {
        Dir::Below => PopupAnchor::below().with_offset(off),
        Dir::Above => PopupAnchor::above().with_offset(off),
        Dir::Left => PopupAnchor::left().with_offset(off),
        Dir::Right => PopupAnchor::right().with_offset(off),
        Dir::AtPoint => PopupAnchor::AtPoint(at),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// PROPERTY — over ARBITRARY (possibly negative-origin) viewports,
    /// random targets, random offsets: when the popup FITS inside the
    /// viewport (pw <= vw, ph <= vh) the returned rect is contained in
    /// the viewport. This is the same containment invariant as the offset
    /// file but with viewport.origin varied (the term existing tests
    /// never moved off zero).
    #[test]
    fn fittable_popup_contained_in_arbitrary_viewport(
        dir in dir_strategy(),
        vx in -500.0f32..500.0,
        vy in -500.0f32..500.0,
        vw in 100.0f32..1000.0,
        vh in 100.0f32..1000.0,
        // popup never larger than the viewport
        pw_frac in 0.05f32..0.95,
        ph_frac in 0.05f32..0.95,
        // target + offset roam widely, incl. outside the viewport
        tx_off in -200.0f32..1200.0,
        ty_off in -200.0f32..1200.0,
        tw in 1.0f32..80.0,
        th in 1.0f32..80.0,
        ox in -300.0f32..300.0,
        oy in -300.0f32..300.0,
    ) {
        let viewport = Rect::new(vx, vy, vw, vh);
        let popup = Size { width: vw * pw_frac, height: vh * ph_frac };
        let target = Rect::new(vx + tx_off - 400.0, vy + ty_off - 400.0, tw, th);
        // AtPoint anchor lands somewhere relative to the viewport.
        let at = Point::new (  vx + tx_off - 400.0,  vy + ty_off - 400.0 );
        let anchor = make_anchor(dir, Point::new (  ox,  oy ), at);

        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, viewport);

        prop_assert!(
            r.origin.x >= vx - 1e-2
                && r.origin.y >= vy - 1e-2
                && r.origin.x + r.size.width <= vx + vw + 1e-2
                && r.origin.y + r.size.height <= vy + vh + 1e-2,
            "fittable popup must be contained in viewport {:?}; got rect {:?}",
            viewport, r
        );
        prop_assert_eq!(r.size, popup, "size must be preserved through clamping");
    }

    /// PROPERTY — clamp NEVER produces NaN/inf even when the popup is
    /// LARGER than the viewport (the underflow branch of the max guard).
    #[test]
    fn oversized_popup_origin_stays_finite_and_at_least_viewport_origin(
        dir in dir_strategy(),
        vx in -300.0f32..300.0,
        vy in -300.0f32..300.0,
        vw in 50.0f32..400.0,
        vh in 50.0f32..400.0,
        // popup deliberately >= viewport on both axes sometimes
        pw in 1.0f32..1200.0,
        ph in 1.0f32..1200.0,
        tx in -100.0f32..500.0,
        ty in -100.0f32..500.0,
    ) {
        let viewport = Rect::new(vx, vy, vw, vh);
        let popup = Size { width: pw, height: ph };
        let target = Rect::new(tx, ty, 30.0, 20.0);
        let at = Point::new (  tx,  ty );
        let anchor = make_anchor(dir, Point::ZERO, at);

        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, viewport);

        prop_assert!(r.origin.x.is_finite() && r.origin.y.is_finite(),
            "origin must stay finite for oversized popups: {:?}", r);
        // When the popup is larger than the viewport on an axis, the clamp
        // pins that origin to viewport.origin (the .max guard). When it
        // fits, origin is also >= viewport.origin. So origin >= origin in
        // BOTH cases (lower bound always holds).
        prop_assert!(r.origin.x >= vx - 1e-2,
            "origin.x must be >= viewport.origin.x; got {} vs {}", r.origin.x, vx);
        prop_assert!(r.origin.y >= vy - 1e-2,
            "origin.y must be >= viewport.origin.y; got {} vs {}", r.origin.y, vy);
    }
}
