//! **Phase 6.3 airtight — certify follow-up: RangeSlider all-NaN VALUE tuple.**
//!
//! The campaign's rs-03 fix finitized the BOUNDS (`range(NaN,..)`); the certify
//! flagged a residual: an all-`(NaN, NaN)` VALUE tuple from the caller's bound
//! `Signal<(f32, f32)>` still produced NaN paint geometry (`NaN.min(NaN)=NaN`,
//! `NaN.clamp(..)=NaN`). A ONE-NaN tuple already recovers via `f32::min`. The fix
//! finitizes a NaN component in `ordered_clamped`, so the painted thumb/track
//! geometry is always finite.
//!
//! AP#18: reverting the `is_nan()` guards in `ordered_clamped` re-introduces NaN
//! origins in the MockPainter op-stream → this re-REDs.
#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::PaintCall;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::range_slider;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

fn rect_finite(r: &Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

#[test]
fn all_nan_value_tuple_paints_finite_geometry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A hostile / computed all-NaN value tuple on the bound signal.
            let bounds = Signal::new((f32::NAN, f32::NAN));
            let rs = range_slider(bounds).range(0.0, 100.0);
            let mock = paint_into_mock(
                &rs,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 200.0,
                        height: 32.0,
                    },
                },
            );
            // Every painted primitive's rect must be finite — NO NaN geometry.
            for call in &mock.calls {
                let rect = match call {
                    PaintCall::FillRect { rect, .. } => Some(rect),
                    PaintCall::FillRrect { rect, .. } => Some(rect),
                    PaintCall::StrokeRrect { rect, .. } => Some(rect),
                    _ => None,
                };
                if let Some(r) = rect {
                    assert!(
                        rect_finite(r),
                        "an all-NaN value tuple leaked NaN paint geometry: {r:?} \
                         (revert of the ordered_clamped is_nan() guards — AP#18)"
                    );
                }
            }
            assert!(
                !mock.calls.is_empty(),
                "the slider must paint something (sanity)"
            );
        });
    });
}
