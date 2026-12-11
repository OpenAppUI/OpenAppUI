//! BEHAVIORAL witness — `PopupAnchor::WindowCenter` centers a popup in the
//! viewport, independent of any trigger rect.
//!
//! The command-driven-popup story (`popup_when`) opens a modal with NO trigger
//! widget, so the natural default anchor must center against the window. This
//! pins the resolver's centering formula + the flip/clamp interactions:
//!
//! 1. A popup smaller than the viewport is placed at the exact center and is
//!    returned UNCLAMPED (it already fits).
//! 2. `target_bounds` is IGNORED (like `AtPoint`) — a wildly-offset trigger
//!    rect does not move a `WindowCenter` popup.
//! 3. A non-origin viewport (a window whose content area does not start at 0,0)
//!    centers within THAT viewport.
//! 4. A popup LARGER than the viewport clamps to the viewport origin (never
//!    escapes top-left), matching the AtPoint-overflow contract.
//! 5. The `offset` field shifts the centered origin.
//! 6. `window_center()` is the zero-offset convenience constructor.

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

// A trigger rect deliberately far from center — a `WindowCenter` popup must
// ignore it entirely.
const BOGUS_TARGET: Rect = Rect {
    origin: Point::new(700.0, 10.0),
    size: Size {
        width: 40.0,
        height: 20.0,
    },
};

#[test]
fn window_center_centers_fitting_popup_unclamped() {
    let popup = Size {
        width: 200.0,
        height: 100.0,
    };
    let rect = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center(),
        BOGUS_TARGET,
        popup,
        VIEWPORT,
    );
    // (800-200)/2 = 300 ; (600-100)/2 = 250
    assert_eq!(
        rect,
        Rect {
            origin: Point::new(300.0, 250.0),
            size: popup,
        },
        "WindowCenter must place a fitting popup at the exact viewport center, unclamped"
    );
}

#[test]
fn window_center_ignores_target_bounds() {
    let popup = Size {
        width: 200.0,
        height: 100.0,
    };
    let with_bogus = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center(),
        BOGUS_TARGET,
        popup,
        VIEWPORT,
    );
    let with_zero = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center(),
        Rect {
            origin: Point::ZERO,
            size: Size::default(),
        },
        popup,
        VIEWPORT,
    );
    assert_eq!(
        with_bogus, with_zero,
        "WindowCenter must ignore target_bounds (like AtPoint)"
    );
}

#[test]
fn window_center_uses_viewport_origin() {
    let popup = Size {
        width: 100.0,
        height: 100.0,
    };
    // A content viewport that starts at (50, 30) — e.g. a window with chrome.
    let viewport = Rect {
        origin: Point::new(50.0, 30.0),
        size: Size {
            width: 400.0,
            height: 300.0,
        },
    };
    let rect = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center(),
        BOGUS_TARGET,
        popup,
        viewport,
    );
    // 50 + (400-100)/2 = 200 ; 30 + (300-100)/2 = 130
    assert_eq!(
        rect.origin,
        Point::new(200.0, 130.0),
        "WindowCenter must center within the viewport, honoring its origin"
    );
}

#[test]
fn window_center_clamps_oversized_popup_to_origin() {
    let popup = Size {
        width: 1000.0,
        height: 900.0,
    };
    let rect = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center(),
        BOGUS_TARGET,
        popup,
        VIEWPORT,
    );
    assert_eq!(
        rect.origin, VIEWPORT.origin,
        "A popup larger than the viewport clamps to the viewport origin (never escapes top-left)"
    );
}

#[test]
fn window_center_applies_offset() {
    let popup = Size {
        width: 200.0,
        height: 100.0,
    };
    let rect = resolve_anchor(
        openapp_geo::LayoutDirection::Ltr,
        PopupAnchor::window_center().with_offset(Point::new(10.0, -20.0)),
        BOGUS_TARGET,
        popup,
        VIEWPORT,
    );
    assert_eq!(
        rect.origin,
        Point::new(310.0, 230.0),
        "WindowCenter offset shifts the centered origin"
    );
}

#[test]
fn window_center_convenience_constructor_is_zero_offset() {
    assert_eq!(
        PopupAnchor::window_center(),
        PopupAnchor::window_center().with_offset(Point::ZERO),
        "window_center() must equal the WindowCenter variant with a zero offset"
    );
}
