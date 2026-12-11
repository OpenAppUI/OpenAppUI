//! **CP-1 (P1) regression — a hue-strip drag to the FAR-RIGHT edge must NOT
//! wrap to red.**
//!
//! `drag_hue` maps `frac` (clamped to the CLOSED `[0, 1]` by
//! `horizontal_fraction`) to a hue. Before the fix it computed `hue =
//! frac * 360.0`, so a drag-captured cursor at/past the right edge yielded
//! `frac == 1.0` → `hue == 360.0`. `Color::from_hsv` wraps `360 % 360 == 0`
//! (pure red), and `paint()` re-derives the hue thumb from the round-tripped
//! color via `(cur.hue() / 360.0) * width`, so the thumb the user dragged to
//! the RIGHT end visibly SNAPPED back to the LEFT and the color flipped
//! violet→red. The entire right edge (and everything to its right, which the
//! drag-capture arm explicitly permits) was a dead/wrap zone.
//!
//! The fix caps the hue strictly below 360 with a margin that survives the
//! 8-bit channel round-trip (`HUE_MAX = 359.5`; `359.999` still u8-quantizes
//! back to red). After the fix, a right-edge hue drag leaves the bound color
//! in the violet band (`hue() > 300`) and the paint-time thumb stays in the
//! rightmost sliver of the strip.
//!
//! **Band-aid-immune.** It paints the REAL widget (populating `hue_rect`),
//! drives the REAL `drag_hue` production path (via `drag_hue_to_for_test`,
//! which is `self.drag_hue(pos)` verbatim), and asserts on `color.peek().hue()`
//! + the recomputed thumb fraction (a pure function of the stored color,
//! exactly the formula `paint()` uses). AP#18: reverting the `.min(HUE_MAX)`
//! in `drag_hue` re-REDs both assertions (`hue()` collapses to ~0, thumb
//! fraction to ~0).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_hue_right_edge_no_wrap
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::color_picker;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 240.0;

#[test]
fn hue_drag_to_right_edge_stays_violet_and_thumb_does_not_snap_left() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed to a cyan-ish hue (200°) with healthy s/v so the decoded
            // hue is unambiguous and the round-trip is stable.
            let seed = Color::from_hsv(200.0, 0.8, 0.8, 1.0);
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());

            // Paint once to populate the cached hue_rect (full-surface bounds).
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);

            let hue_rect = picker.hue_rect_for_test();
            assert!(
                hue_rect.size.width > 0.0,
                "precondition: hue_rect must be populated by paint"
            );

            // Drive a hue drag to (or past) the EXACT right edge — the
            // drag-capture arm explicitly supports a cursor at/beyond the edge.
            let right_edge = openapp_geo::space::Point::new(
                hue_rect.origin.x + hue_rect.size.width,
                hue_rect.origin.y + hue_rect.size.height * 0.5,
            );
            picker.drag_hue_to_for_test(right_edge);

            let now = color.peek();
            let h = now.hue();

            // (1) The bound color stays in the violet/magenta band — it must
            // NOT have wrapped to red (hue ~0). Before the fix this was 0.0.
            assert!(
                h > 300.0,
                "CP-1: a hue drag to the far-RIGHT edge must keep the color in the violet band \
                 (hue() > 300), NOT wrap to red (hue ~0). Got hue() = {h} (RGB \
                 #{:02X}{:02X}{:02X}). AP#18: reverting `.min(HUE_MAX)` in drag_hue re-REDs this \
                 (360 % 360 == 0 → red).",
                now.r(),
                now.g(),
                now.b()
            );

            // (2) The paint-time hue thumb (a pure function of the stored
            // color, exactly `(cur.hue() / 360.0) * width`) must stay in the
            // rightmost sliver of the strip — NOT collapse to the far left.
            let thumb_frac = h / 360.0;
            assert!(
                thumb_frac > 0.95,
                "CP-1: the hue thumb position (hue/360) must stay near the RIGHT end of the strip \
                 after a right-edge drag (> 0.95), not snap back to the left. Got thumb_frac = \
                 {thumb_frac} (hue = {h}).",
            );
        });
    });
}

/// A hue drag PAST the right edge (drag-capture wandering well beyond the
/// strip) must behave identically — the clamp + cap keep it in the violet band
/// rather than wrapping. Guards the "everything to the right of the edge is a
/// dead zone" half of CP-1.
#[test]
fn hue_drag_past_right_edge_does_not_wrap_to_red() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = Color::from_hsv(200.0, 0.8, 0.8, 1.0);
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());

            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);
            let hue_rect = picker.hue_rect_for_test();

            // Cursor 500px past the right edge.
            let far = openapp_geo::space::Point::new(
                hue_rect.origin.x + hue_rect.size.width + 500.0,
                hue_rect.origin.y + hue_rect.size.height * 0.5,
            );
            picker.drag_hue_to_for_test(far);

            let h = color.peek().hue();
            assert!(
                h > 300.0,
                "CP-1: a hue drag dragged WELL PAST the right edge must still land in the violet \
                 band (hue() > 300), not wrap to red. Got hue() = {h}."
            );
        });
    });
}
