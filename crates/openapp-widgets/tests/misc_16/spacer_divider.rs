//! Spacer + Divider assertion tests (P1.8, refreshed P3.5.1-fix3).
//!
//! Tests:
//! - `spacer_unbounded_pre_measure_reports_zero`
//! - `spacer_of_returns_fixed_size`
//! - `divider_horizontal_paints_full_width_thin_rect`
//! - `divider_vertical_paints_full_height_thin_rect`

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::{divider_horizontal, divider_vertical, spacer, spacer_of};

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, solved_size, PaintCall};

const SURFACE_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 40.0,
    },
};

/// **P3.5.1-fix3 contract:** unbounded `spacer()` reports `(0, 0)`
/// during pre-measure. Spacer's intrinsic size is ZERO; main-axis
/// space absorption is driven by `flex_grow: 1.0` on the Taffy leaf
/// style (emitted by `flex_helper::constrain_child_for_flex` when
/// the child's `type_name() == "Spacer"`), NOT by Spacer claiming
/// `c.max` during pre-measure.
///
/// **Why the contract changed.** Pre-fix3 (`c.constrain(c.max)`)
/// caused a Row containing `[button_intrinsics + Spacer]` to
/// pre-measure to `sum(button_intrinsics) + parent_max`; Taffy's
/// default `flex_shrink: 1.0` then proportionally crushed every
/// child including the intrinsic-sized buttons, producing the
/// button-text-overflow defect surfaced in `examples/todo`.
/// Reporting `(0, 0)` here + emitting `flex_grow: 1.0` on the
/// leaf gives Taffy a coherent picture: intrinsic children settle
/// at their pre-measured sizes, and the remaining slack flows to
/// the Spacer via the standard CSS flex-grow semantic. See
/// `crates/openapp-widgets/src/spacer.rs:65-87` and
/// `crates/openapp-widgets/src/flex_helper.rs::constrain_child_for_flex`.
// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Spacer pre-measure reports (0,0) so slack absorption comes from flex_grow not from claiming parent_max
#[test]
fn spacer_unbounded_pre_measure_reports_zero() {
    let constraints = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: 200.0,
            height: 40.0,
        },
    };
    let size = on_main(move || {
        let s = || spacer();
        solved_size(constraints, s)
    });
    assert_eq!(
        size.width, 0.0,
        "P3.5.1-fix3 contract — Spacer's intrinsic pre-measure width \
         must be 0.0 (slack absorption via flex_grow:1.0 on the leaf, \
         NOT via claiming parent_max). Got {}.",
        size.width
    );
    assert_eq!(
        size.height, 0.0,
        "P3.5.1-fix3 contract — Spacer's intrinsic pre-measure height \
         must be 0.0. Got {}.",
        size.height
    );
}

/// `spacer_of(n)` reports `(n, n)` constrained by the parent. Phase-1
/// simplification: the spacer doesn't yet know which axis is "main" —
/// the parent's flex direction would clamp the cross axis if the leaf
/// were placed inside a flex container; standalone we observe (n, n).
#[test]
fn spacer_of_returns_fixed_size() {
    let constraints = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: 1000.0,
            height: 1000.0,
        },
    };
    let size = on_main(move || {
        let s = || spacer_of(20.0);
        solved_size(constraints, s)
    });
    assert_eq!(
        size.width, 20.0,
        "expected width = 20.0, got {}",
        size.width
    );
    assert_eq!(
        size.height, 20.0,
        "expected height = 20.0, got {}",
        size.height
    );
}

/// `divider_horizontal()` paints a thin filled rectangle whose width
/// matches the full surface width and whose height equals the
/// configured thickness (default 1.0).
#[test]
fn divider_horizontal_paints_full_width_thin_rect() {
    let painter = on_main(|| {
        let d = divider_horizontal();
        paint_into_mock(&d, SURFACE_BOUNDS)
    });
    let mut found = false;
    for c in &painter.calls {
        if let PaintCall::FillRect { rect, .. } = c {
            // The painter recorded a fill_rect call; verify the
            // dimensions match a horizontal divider of thickness 1.0
            // across the full surface width.
            assert!(
                (rect.size.width - SURFACE_BOUNDS.size.width).abs() < 0.001,
                "horizontal divider width = {} (expected {})",
                rect.size.width,
                SURFACE_BOUNDS.size.width,
            );
            assert!(
                (rect.size.height - 1.0).abs() < 0.001,
                "horizontal divider height = {} (expected 1.0)",
                rect.size.height,
            );
            assert!(
                (rect.origin.x - 0.0).abs() < 0.001,
                "horizontal divider origin.x = {} (expected 0)",
                rect.origin.x,
            );
            found = true;
            break;
        }
    }
    assert!(
        found,
        "expected at least one FillRect call from horizontal divider; calls = {:?}",
        painter.calls
    );
}

/// `divider_vertical()` paints a thin filled rectangle whose height
/// matches the full surface height and whose width equals the
/// configured thickness (default 1.0).
#[test]
fn divider_vertical_paints_full_height_thin_rect() {
    let painter = on_main(|| {
        let d = divider_vertical();
        paint_into_mock(&d, SURFACE_BOUNDS)
    });
    let mut found = false;
    for c in &painter.calls {
        if let PaintCall::FillRect { rect, .. } = c {
            assert!(
                (rect.size.height - SURFACE_BOUNDS.size.height).abs() < 0.001,
                "vertical divider height = {} (expected {})",
                rect.size.height,
                SURFACE_BOUNDS.size.height,
            );
            assert!(
                (rect.size.width - 1.0).abs() < 0.001,
                "vertical divider width = {} (expected 1.0)",
                rect.size.width,
            );
            assert!(
                (rect.origin.y - 0.0).abs() < 0.001,
                "vertical divider origin.y = {} (expected 0)",
                rect.origin.y,
            );
            found = true;
            break;
        }
    }
    assert!(
        found,
        "expected at least one FillRect call from vertical divider; calls = {:?}",
        painter.calls
    );
}
