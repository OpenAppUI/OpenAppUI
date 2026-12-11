//! Phase 4.13 COVERAGE PROBE — Divider `inset` shrinks the painted line
//! along its run and the line sits centred across it.
//!
//! **hairline-parts — CONTRACT CHANGE (approved by the coordinator), not a
//! re-point.** The four-sided `Divider::inset(Insets)` builder is deliberately
//! removed. The divider's rule is now the shared `HairlineStyle` part
//! (`Divider::rule_style`), whose `inset` means ONE thing on every widget:
//! a SYMMETRIC trim from BOTH ends ALONG the rule's run. It never touches the
//! cross axis; the rule is CENTRED on the cross axis of the box the divider was
//! laid out into (room around a rule is layout, not a part of the rule).
//!
//! Old expectation (removed API): horizontal divider, surface 200×40, inset
//! `{left:10, right:20, top:4, bottom:0}` → rect `(10, 4) 170×1` — the line
//! anchored at the inset's TOP edge, trimmed asymmetrically. Vertical, surface
//! 40×200, `{top:6, bottom:12, left:3}` → rect `(3, 6) 1×182`.
//!
//! New expectation (this file):
//!
//! - Horizontal divider, surface 200×40, `thickness 2, inset 15`:
//!     * width  == 200 − 2·15 == 170   (trimmed at BOTH ends of the run)
//!     * origin.x == 0 + 15 == 15      (symmetric: leading trim == inset)
//!     * origin.y == (40 − 2)/2 == 19  (CENTRED across the run)
//!     * height == thickness == 2      (cross extent is the thickness only)
//! - Vertical divider, surface 40×200, `thickness 2, inset 9`:
//!     * height == 200 − 2·9 == 182, origin.y == 9
//!     * origin.x == (40 − 2)/2 == 19, width == 2
//!
//! Each assertion fails if the inset were ignored (full run at the box's
//! edge), applied to the cross axis, or if the line were top/left-anchored
//! instead of centred, so none are vacuous. Even thicknesses keep every edge
//! on a whole pixel, so the paint-time pixel snap is the identity here.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widget::HairlineStyle;
use openapp_widgets::{divider_horizontal, divider_vertical};

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, PaintCall};

/// Pull the single recorded `FillRect` from a mock painter. Divider's
/// `paint` emits exactly one `fill_rect`; fail loudly if the shape
/// changed so the probe never silently passes on a missing call.
fn sole_fill_rect(painter: &common::MockPainter) -> Rect {
    let mut found: Option<Rect> = None;
    for c in &painter.calls {
        if let PaintCall::FillRect { rect, .. } = c {
            assert!(
                found.is_none(),
                "Divider::paint emitted more than one FillRect; calls = {:?}",
                painter.calls
            );
            found = Some(*rect);
        }
    }
    found.unwrap_or_else(|| {
        panic!(
            "expected exactly one FillRect from Divider::paint; calls = {:?}",
            painter.calls
        )
    })
}

const EPS: f32 = 0.001;

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < EPS,
        "{what} = {actual} (expected {expected})"
    );
}

/// Horizontal rule: the inset trims both ends of the (horizontal) run, and
/// the rule is centred vertically in the 40 px box.
#[test]
fn horizontal_inset_trims_both_ends_and_the_rule_is_centred_across() {
    const SURFACE: Rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: 40.0,
        },
    };
    let painter = on_main(|| {
        let d = divider_horizontal().rule_style(HairlineStyle::new().thickness(2.0).inset(15.0));
        paint_into_mock(&d, SURFACE)
    });
    let rect = sole_fill_rect(&painter);
    assert_close(
        rect.size.width,
        170.0,
        "width (200 − 2·inset 15; 200 = inset ignored)",
    );
    assert_close(rect.origin.x, 15.0, "origin.x (leading trim = inset)");
    assert_close(
        rect.origin.y,
        19.0,
        "origin.y ((40 − 2)/2 centred; 0 = top-anchored)",
    );
    assert_close(
        rect.size.height,
        2.0,
        "height (= thickness; inset never touches the cross axis)",
    );
}

/// Vertical rule: the inset trims the top and bottom of the (vertical) run,
/// and the rule is centred horizontally in the 40 px box.
#[test]
fn vertical_inset_trims_both_ends_and_the_rule_is_centred_across() {
    const SURFACE: Rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 40.0,
            height: 200.0,
        },
    };
    let painter = on_main(|| {
        let d = divider_vertical().rule_style(HairlineStyle::new().thickness(2.0).inset(9.0));
        paint_into_mock(&d, SURFACE)
    });
    let rect = sole_fill_rect(&painter);
    assert_close(
        rect.size.height,
        182.0,
        "height (200 − 2·inset 9; 200 = inset ignored)",
    );
    assert_close(rect.origin.y, 9.0, "origin.y (leading trim = inset)");
    assert_close(
        rect.origin.x,
        19.0,
        "origin.x ((40 − 2)/2 centred; 0 = left-anchored)",
    );
    assert_close(
        rect.size.width,
        2.0,
        "width (= thickness; inset never touches the cross axis)",
    );
}
