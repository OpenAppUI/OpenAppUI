//! ARCHITECTURE §3.11 (Popup) — BREADTH coverage + PROPERTY tests for
//! [`openapp_widget::resolve_anchor`]: per-axis offset application across
//! all four directional variants, flip-on-overflow on BOTH axes
//! (vertical Below↔Above AND horizontal Left↔Right), and the
//! "preferred fits ⇒ return preferred unchanged" / "flipped fits ⇒
//! return flipped" / "neither fits ⇒ clamp" ladder.
//!
//! Distinct from the existing in-module unit tests + the PLAN §8.5 #37
//! ship-gate (`popup_anchor_and_dismiss.rs`):
//!   - existing tests use `Point::ZERO` offsets ONLY; this file exercises
//!     non-zero per-axis offsets on every variant, incl. offsets large
//!     enough to force a flip/clamp.
//!   - existing tests flip only Below→Above; this file flips Right→Left
//!     and Left→Right (the horizontal axis was never exercised).
//!
//! `resolve_anchor` is a PURE geometry function (no `Runtime`, no signal,
//! no thread affinity) so the proptest body runs directly on the test
//! thread — no `on_main` worker needed.
//!
//! NAMING: `cov_s3_11_*` per the Stage-2 BREADTH brief (the RED gap-pins
//! live separately in PR #14 `arch_s3_*` and are NOT recreated here).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_widget::{resolve_anchor, PopupAnchor};
use proptest::prelude::*;

// A generous fixed viewport for the example-based breadth cases.
fn vp() -> Rect {
    Rect::new(0.0, 0.0, 800.0, 600.0)
}

fn rect_inside(rect: Rect, viewport: Rect) -> bool {
    rect.origin.x >= viewport.origin.x - 1e-3
        && rect.origin.y >= viewport.origin.y - 1e-3
        && rect.origin.x + rect.size.width <= viewport.origin.x + viewport.size.width + 1e-3
        && rect.origin.y + rect.size.height <= viewport.origin.y + viewport.size.height + 1e-3
}

// ════════════════════════════════════════════════════════════════════
// (1) EXAMPLE-BASED BREADTH — offset application on each directional
//     variant (preferred fits, so the offset is observable verbatim).
// ════════════════════════════════════════════════════════════════════

#[test]
fn below_applies_per_axis_offset_when_fits() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup = Size {
        width: 60.0,
        height: 40.0,
    };
    let off = Point::new(7.0, 11.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below().with_offset(off),
        target,
        popup,
        vp(),
    );
    // Below origin = (target.x + off.x, target.bottom + off.y).
    assert_eq!(
        r.origin,
        Point::new(100.0 + 7.0, 130.0 + 11.0),
        "Below must add offset.x to origin.x and offset.y to (target.bottom)"
    );
    assert_eq!(r.size, popup, "size must be untouched by offset");
}

#[test]
fn above_applies_per_axis_offset_when_fits() {
    let target = Rect::new(100.0, 300.0, 50.0, 30.0);
    let popup = Size {
        width: 60.0,
        height: 40.0,
    };
    let off = Point::new(-5.0, 9.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::above().with_offset(off),
        target,
        popup,
        vp(),
    );
    // Above origin = (target.x + off.x, target.top - popup.height + off.y).
    assert_eq!(
        r.origin,
        Point::new(100.0 - 5.0, 300.0 - 40.0 + 9.0),
        "Above must add offset.x and (target.top - popup.height + offset.y)"
    );
}

#[test]
fn right_applies_per_axis_offset_when_fits() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup = Size {
        width: 60.0,
        height: 40.0,
    };
    let off = Point::new(4.0, -3.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::right().with_offset(off),
        target,
        popup,
        vp(),
    );
    // Right origin = (target.right + off.x, target.y + off.y).
    assert_eq!(
        r.origin,
        Point::new(150.0 + 4.0, 100.0 - 3.0),
        "Right must add offset.x to target.right and offset.y to target.y"
    );
}

#[test]
fn left_applies_per_axis_offset_when_fits() {
    let target = Rect::new(300.0, 100.0, 50.0, 30.0);
    let popup = Size {
        width: 60.0,
        height: 40.0,
    };
    let off = Point::new(6.0, 8.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::left().with_offset(off),
        target,
        popup,
        vp(),
    );
    // Left origin = (target.left - popup.width + off.x, target.y + off.y).
    assert_eq!(
        r.origin,
        Point::new(300.0 - 60.0 + 6.0, 100.0 + 8.0),
        "Left must compute (target.left - popup.width + offset.x)"
    );
}

#[test]
fn at_point_applies_no_offset_field_and_ignores_target() {
    // AtPoint has no offset field; the explicit point is the origin and
    // target_bounds is ignored entirely.
    let ignored_target = Rect::new(999.0, 999.0, 1.0, 1.0);
    let popup = Size {
        width: 50.0,
        height: 25.0,
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::AtPoint(Point::new(200.0, 150.0)),
        ignored_target,
        popup,
        vp(),
    );
    assert_eq!(r.origin, Point::new(200.0, 150.0));
    assert_eq!(r.size, popup);
}

// ════════════════════════════════════════════════════════════════════
// (2) HORIZONTAL-AXIS FLIP — the existing suite only flips Below→Above.
//     These pin Right→Left and Left→Right flip-on-overflow.
// ════════════════════════════════════════════════════════════════════

#[test]
fn right_overflows_flips_to_left() {
    // Target hugging the right edge — Right would push the popup off the
    // right side, so resolve flips to Left.
    let target = Rect::new(750.0, 100.0, 40.0, 30.0); // right = 790
    let popup = Size {
        width: 100.0,
        height: 50.0,
    };
    // Right preferred: x = 790, x+w = 890 > 800 → overflow.
    // Left flipped:    x = 750 - 100 = 650, x+w = 750 <= 800 → fits.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::right(),
        target,
        popup,
        vp(),
    );
    assert_eq!(
        r.origin.x, 650.0,
        "Right overflow on the right edge must flip to a Left placement"
    );
    assert!(
        rect_inside(r, vp()),
        "flipped Left rect must fit the viewport"
    );
}

#[test]
fn left_overflows_flips_to_right() {
    // Target hugging the left edge — Left would push the popup off the
    // left side (negative x), so resolve flips to Right.
    let target = Rect::new(20.0, 100.0, 40.0, 30.0); // left = 20
    let popup = Size {
        width: 100.0,
        height: 50.0,
    };
    // Left preferred: x = 20 - 100 = -80 < 0 → overflow.
    // Right flipped:  x = 20 + 40 = 60, x+w = 160 <= 800 → fits.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::left(),
        target,
        popup,
        vp(),
    );
    assert_eq!(
        r.origin.x, 60.0,
        "Left overflow on the left edge must flip to a Right placement"
    );
    assert!(
        rect_inside(r, vp()),
        "flipped Right rect must fit the viewport"
    );
}

#[test]
fn above_overflows_flips_to_below() {
    // Mirror of the existing Below→Above test for the other vertical dir.
    let target = Rect::new(100.0, 20.0, 50.0, 30.0); // top = 20
    let popup = Size {
        width: 80.0,
        height: 100.0,
    };
    // Above preferred: y = 20 - 100 = -80 < 0 → overflow.
    // Below flipped:   y = 20 + 30 = 50, y+h = 150 <= 600 → fits.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::above(),
        target,
        popup,
        vp(),
    );
    assert_eq!(
        r.origin.y, 50.0,
        "Above overflow at the top must flip to a Below placement"
    );
}

// ════════════════════════════════════════════════════════════════════
// (3) OFFSET-INDUCED FLIP — a non-zero offset that PUSHES an
//     otherwise-fitting preferred rect off-screen must still flip/clamp.
//     This exercises the offset → overflow → flip interaction the
//     existing zero-offset tests can't reach.
// ════════════════════════════════════════════════════════════════════

#[test]
fn below_with_large_positive_y_offset_overflows_and_flips() {
    // Target mid-viewport; Below normally fits, but a big +y offset
    // pushes the popup past the bottom edge, forcing a flip to Above.
    let target = Rect::new(100.0, 450.0, 50.0, 30.0); // bottom = 480
    let popup = Size {
        width: 80.0,
        height: 100.0,
    };
    let off = Point::new(0.0, 80.0);
    // Below preferred: y = 480 + 80 = 560, y+h = 660 > 600 → overflow.
    // Above flipped:   y = 450 - 100 + 80 = 430, y+h = 530 <= 600 → fits.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below().with_offset(off),
        target,
        popup,
        vp(),
    );
    assert_eq!(
        r.origin.y, 430.0,
        "a +y offset that pushes Below off-screen must flip to Above (offset carried into the flip)"
    );
    assert!(rect_inside(r, vp()));
}

// ════════════════════════════════════════════════════════════════════
// (4) PROPERTY TESTS — invariants over random anchors / offsets /
//     targets / popup sizes inside a fixed viewport.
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

    /// PROPERTY 1 — `resolve_anchor` NEVER modifies the popup's size.
    /// Only the origin is ever adjusted (flip / clamp). A mutation that
    /// shrank the popup to fit would break this.
    #[test]
    fn size_is_always_preserved(
        dir in dir_strategy(),
        ox in -400.0f32..400.0,
        oy in -400.0f32..400.0,
        tx in 0.0f32..760.0,
        ty in 0.0f32..560.0,
        tw in 1.0f32..120.0,
        th in 1.0f32..120.0,
        pw in 10.0f32..500.0,
        ph in 10.0f32..400.0,
        ax in 0.0f32..800.0,
        ay in 0.0f32..600.0,
    ) {
        let anchor = make_anchor(dir, Point::new (  ox,  oy ), Point::new (  ax,  ay ));
        let target = Rect::new(tx, ty, tw, th);
        let popup = Size { width: pw, height: ph };
        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, vp());
        prop_assert_eq!(r.size, popup, "resolve_anchor must never resize the popup");
    }

    /// PROPERTY 2 — when the popup FITS inside the viewport (width and
    /// height both <= viewport), the returned rect is fully on-screen
    /// for EVERY anchor + offset combination. (Clamping is sound: a
    /// fittable popup is always placed entirely inside.)
    #[test]
    fn fittable_popup_always_lands_on_screen(
        dir in dir_strategy(),
        ox in -400.0f32..400.0,
        oy in -400.0f32..400.0,
        tx in 0.0f32..760.0,
        ty in 0.0f32..560.0,
        tw in 1.0f32..120.0,
        th in 1.0f32..120.0,
        // popup strictly smaller than the 800x600 viewport
        pw in 10.0f32..790.0,
        ph in 10.0f32..590.0,
        ax in 0.0f32..800.0,
        ay in 0.0f32..600.0,
    ) {
        let anchor = make_anchor(dir, Point::new (  ox,  oy ), Point::new (  ax,  ay ));
        let target = Rect::new(tx, ty, tw, th);
        let popup = Size { width: pw, height: ph };
        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, vp());
        prop_assert!(
            rect_inside(r, vp()),
            "a fittable popup must be placed fully inside the viewport: rect={:?}",
            r
        );
    }

    /// PROPERTY 3 — origin is always finite (no NaN / inf leaks from the
    /// arithmetic) for any input in range.
    #[test]
    fn origin_is_always_finite(
        dir in dir_strategy(),
        ox in -1000.0f32..1000.0,
        oy in -1000.0f32..1000.0,
        tx in -500.0f32..1300.0,
        ty in -500.0f32..1100.0,
        tw in 0.0f32..300.0,
        th in 0.0f32..300.0,
        pw in 0.0f32..2000.0,
        ph in 0.0f32..2000.0,
        ax in -500.0f32..1300.0,
        ay in -500.0f32..1100.0,
    ) {
        let anchor = make_anchor(dir, Point::new (  ox,  oy ), Point::new (  ax,  ay ));
        let target = Rect::new(tx, ty, tw, th);
        let popup = Size { width: pw, height: ph };
        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, vp());
        prop_assert!(r.origin.x.is_finite(), "origin.x must be finite, got {}", r.origin.x);
        prop_assert!(r.origin.y.is_finite(), "origin.y must be finite, got {}", r.origin.y);
    }

    /// PROPERTY 4 — directional anchors: if the PREFERRED placement
    /// already fits, resolve returns it VERBATIM (no spurious flip /
    /// clamp). This pins the early-return at the top of resolve_anchor.
    #[test]
    fn preferred_returned_unchanged_when_it_fits(
        dir in prop_oneof![Just(Dir::Below), Just(Dir::Above), Just(Dir::Left), Just(Dir::Right)],
        ox in -30.0f32..30.0,
        oy in -30.0f32..30.0,
        // keep the target central so a small popup + small offset always fits
        tx in 200.0f32..400.0,
        ty in 200.0f32..300.0,
        tw in 10.0f32..40.0,
        th in 10.0f32..40.0,
        pw in 10.0f32..80.0,
        ph in 10.0f32..80.0,
    ) {
        let off = Point::new (  ox,  oy );
        let anchor = make_anchor(dir, off, Point::ZERO);
        let target = Rect::new(tx, ty, tw, th);
        let popup = Size { width: pw, height: ph };

        // Independent re-computation of the preferred origin (oracle).
        let want = match dir {
            Dir::Below => Point::new (  tx + ox,  ty + th + oy ),
            Dir::Above => Point::new (  tx + ox,  ty - ph + oy ),
            Dir::Left  => Point::new (  tx - pw + ox,  ty + oy ),
            Dir::Right => Point::new (  tx + tw + ox,  ty + oy ),
            Dir::AtPoint => unreachable!(),
        };
        // Only assert when the oracle's preferred rect genuinely fits.
        let preferred = Rect { origin: want, size: popup };
        prop_assume!(rect_inside(preferred, vp()));

        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr, anchor, target, popup, vp());
        prop_assert!(
            (r.origin.x - want.x).abs() < 1e-3 && (r.origin.y - want.y).abs() < 1e-3,
            "fitting preferred placement must be returned unchanged: got {:?} want {:?}",
            r.origin, want
        );
    }

    /// PROPERTY 5 — AtPoint with an in-viewport point that leaves room
    /// for the popup is returned VERBATIM (no flip, no clamp). AtPoint
    /// has no opposite direction so flip_direction returns None.
    #[test]
    fn at_point_in_bounds_is_identity(
        px in 0.0f32..600.0,
        py in 0.0f32..400.0,
        pw in 10.0f32..150.0,
        ph in 10.0f32..150.0,
    ) {
        // Constrain so the popup at (px,py) fits.
        prop_assume!(px + pw <= 800.0 && py + ph <= 600.0);
        let popup = Size { width: pw, height: ph };
        let r = resolve_anchor(openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::AtPoint(Point::new (  px,  py )),
            Rect::default(),
            popup,
            vp(),
        );
        prop_assert_eq!(r.origin, Point::new (  px,  py ),
            "an in-bounds AtPoint must be the identity placement");
    }
}
