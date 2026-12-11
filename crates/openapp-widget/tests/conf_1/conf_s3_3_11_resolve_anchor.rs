//! CONFORMANCE (GREEN) — ARCHITECTURE.md §3.11 `PopupAnchor` enum +
//! `resolve_anchor` 5-step flip-on-overflow algorithm.
//!
//! These assert the DOC-CLAIMED contract (ARCHITECTURE.md L1450-1500), not
//! merely whatever the code returns: each assertion encodes the placement
//! formula / flip rule the spec mandates.
//!
//! Doc features:
//!   * L1451-1456: `PopupAnchor` variants Below/Above/Left/Right/AtPoint.
//!   * L1460-1464: convenience constructors below()/above()/left()/right()
//!     /at_point(p).
//!   * L1467-1472: `resolve_anchor(anchor, target_bounds, popup_size,
//!     viewport) -> Rect`.
//!   * L1494-1500: 5-step flip — preferred → fits? return → flip → fits?
//!     return → both overflow? pick side with MORE space + clamp →
//!     AtPoint clamps directly (no flip).
//!
//! Code (CONFORMANT): crates/openapp-widget/src/popup.rs:80-152 (enum +
//!   ctors), :192-219 (resolve_anchor), :211-215 (the "more space" tie-
//!   break — picks the LARGER `direction_space`).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_widget::{resolve_anchor, PopupAnchor};

const VIEWPORT: Rect = Rect {
    origin: Point::new(0.0, 0.0),
    size: Size {
        width: 800.0,
        height: 600.0,
    },
};

// ─── PopupAnchor convenience constructors (L1460-1464) ─────────────────

// §3.11 L1460-1464: the convenience constructors build the matching
// directional variant with a zero offset.
#[test]
fn popup_anchor_convenience_constructors_conform() {
    // The variants are `#[non_exhaustive]` (P1 variant (d)): read, not built.
    assert!(
        matches!(PopupAnchor::below(), PopupAnchor::Below { offset, .. } if offset == Point::ZERO),
        "§3.11 L1460: below() must equal the Below variant with a zero offset"
    );
    // The variants are `#[non_exhaustive]` (P1 variant (d)): read, not built.
    assert!(
        matches!(PopupAnchor::above(), PopupAnchor::Above { offset, .. } if offset == Point::ZERO),
        "§3.11 L1461: above() must equal the Above variant with a zero offset"
    );
    // The variants are `#[non_exhaustive]` (P1 variant (d)): read, not built.
    assert!(
        matches!(PopupAnchor::left(), PopupAnchor::Left { offset, .. } if offset == Point::ZERO),
        "§3.11 L1462: left() must equal the Left variant with a zero offset"
    );
    // The variants are `#[non_exhaustive]` (P1 variant (d)): read, not built.
    assert!(
        matches!(PopupAnchor::right(), PopupAnchor::Right { offset, .. } if offset == Point::ZERO),
        "§3.11 L1463: right() must equal the Right variant with a zero offset"
    );
    let p = Point::new(12.0, 34.0);
    assert_eq!(
        PopupAnchor::at_point(p),
        PopupAnchor::AtPoint(p),
        "§3.11 L1464: at_point(p) == AtPoint(p)"
    );
}

// ─── resolve_anchor step 1+2: preferred fits → return it (L1496-1497) ──

// §3.11 L1496-1497 + the Below formula at popup.rs:226-232: when the
// preferred Below rect fits, resolve_anchor returns origin
// (target.x, target.bottom).
#[test]
fn resolve_anchor_below_fits_returns_preferred() {
    let target = Rect::new(100.0, 100.0, 50.0, 30.0);
    let popup = Size {
        width: 200.0,
        height: 100.0,
    };
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        VIEWPORT,
    );
    assert_eq!(
        r.origin,
        Point::new(100.0, 130.0),
        "§3.11 L1496-1497: Below fits → origin (target.x, target.bottom=130)"
    );
    assert_eq!(r.size, popup, "§3.11: resolved rect keeps popup_size");
}

// ─── resolve_anchor step 3: overflow → flip to opposite (L1498) ────────

// §3.11 L1498: a Below anchor whose preferred rect overflows the bottom
// edge flips to Above and returns the fitted above-rect (origin
// target.top - popup.height).
#[test]
fn resolve_anchor_below_overflow_flips_to_above() {
    // Target near the bottom: Below would push the popup past viewport.
    let target = Rect::new(100.0, 560.0, 50.0, 30.0);
    let popup = Size {
        width: 200.0,
        height: 100.0,
    };
    // Below origin.y would be 560+30=590, +100 height = 690 > 600 → overflow.
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        VIEWPORT,
    );
    assert_eq!(
        r.origin,
        Point::new(100.0, 460.0),
        "§3.11 L1498: Below overflows bottom → flip to Above → origin \
         (target.x, target.top - popup.height = 560-100 = 460)"
    );
}

// ─── resolve_anchor step 4: both overflow → pick MORE space + clamp ────

// §3.11 L1499: when neither preferred nor flipped fits, resolve_anchor
// picks the side with MORE space and clamps. With the target slightly
// below mid-height in a tall-popup scenario, ABOVE has more room than
// BELOW, so the result clamps toward the top (origin.y == 0), NOT the
// bottom. This pins the "more space" tie-break (popup.rs:211-215): a
// mutation inverting the comparison would clamp to the bottom instead.
#[test]
fn resolve_anchor_no_side_fits_picks_side_with_more_space_and_clamps() {
    // Popup taller than the viewport so NO side can fit.
    let popup = Size {
        width: 200.0,
        height: 700.0,
    };
    // Target at y=450 (h=30): space below = 600-(450+30)=120; space above
    // = 450. Above has MORE space → conformant code clamps toward the top
    // (origin.y == 0).
    let target = Rect::new(100.0, 450.0, 50.0, 30.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::below(),
        target,
        popup,
        VIEWPORT,
    );
    assert_eq!(
        r.origin.y, 0.0,
        "§3.11 L1499 (popup.rs:211-215): neither side fits → pick the side with \
         MORE space (Above: 450px > Below: 120px) → clamp to top edge \
         (origin.y == 0). A comparison-inversion mutation would clamp to the \
         bottom (origin.y == 150) and fail this assertion."
    );
}

// ─── resolve_anchor step 5: AtPoint clamps directly, no flip (L1500) ───

// §3.11 L1500: AtPoint never flips — it places at the given point and only
// clamps to keep the rect inside the viewport.
#[test]
fn resolve_anchor_at_point_clamps_without_flip() {
    let popup = Size {
        width: 100.0,
        height: 80.0,
    };
    // A point near the right/bottom corner that would overflow.
    let p = Point::new(780.0, 580.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::at_point(p),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        popup,
        VIEWPORT,
    );
    // Clamp keeps the rect fully inside: max_x = 800-100 = 700, max_y =
    // 600-80 = 520. No flip occurs (AtPoint has no opposite direction).
    assert_eq!(
        r.origin,
        Point::new(700.0, 520.0),
        "§3.11 L1500: AtPoint clamps directly (no flip) → origin clamped to \
         (viewport.right - popup.width, viewport.bottom - popup.height)"
    );
    assert_eq!(r.size, popup, "§3.11: AtPoint keeps popup_size");
}

// §3.11 L1500: an AtPoint already inside the viewport is returned
// unchanged (clamp is a no-op).
#[test]
fn resolve_anchor_at_point_inside_viewport_is_unchanged() {
    let popup = Size {
        width: 100.0,
        height: 80.0,
    };
    let p = Point::new(200.0, 150.0);
    let r = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::at_point(p),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        popup,
        VIEWPORT,
    );
    assert_eq!(
        r.origin, p,
        "§3.11 L1500: AtPoint inside the viewport is placed exactly at p (no flip, no clamp)"
    );
}
