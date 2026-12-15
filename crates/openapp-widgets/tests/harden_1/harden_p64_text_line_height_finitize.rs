//! **phase6.4-airtight [TEXT] bug #18 (P2) — widget-side finitize.** RED-first,
//! band-aid-immune.
//!
//! A `Text::line_height(NaN / +Inf / 0.0 / -1.0)` must paint a FINITE,
//! non-negative-height paragraph (the value is rejected to "natural metrics"
//! at the builder / engine guard). AND a `line_height(0.0)` and a
//! `line_height(NaN)` must NOT collide to one cache fingerprint — pre-fix both
//! encode to discriminant 0, so a NaN paragraph cross-serves a 0.0 cached Arc.
//! After the reject they both behave as "no override" (the SAME natural
//! metrics), which is the correct collapse: distinct from any finite override.
//!
//! Band-aid-immune observable: the painted `Paragraph::intrinsic_size().height`
//! captured by MockPainter — the REAL shaped geometry, not a cache key.
//!
//! AP#18: reverting the builder/engine finite-reject re-non-finites the
//! painted height (`is_finite()` fails).
//!
//! DO NOT delete, #[ignore], or weaken this test.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::{on_main, paint_into_mock};

const BODY: &str = "alpha bravo charlie delta echo foxtrot golf hotel india";
const BOX_W: f32 = 90.0;
const FONT: f32 = 14.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX_W,
            height: 100_000.0,
        },
    }
}

fn painted_height(widget: &openapp_widgets::Text) -> f32 {
    let mock = paint_into_mock(widget, bounds());
    mock.calls
        .iter()
        .find_map(|c| c.paragraph_intrinsic_size())
        .expect("Text::paint must emit one draw_paragraph(_cached) call")
        .height
}

#[test]
fn pathological_line_height_paints_finite_height() {
    on_main(|| {
        for &lh in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, 1e30] {
            let w = text(BODY).font_size(FONT).line_height(lh);
            let h = painted_height(&w);
            assert!(
                h.is_finite() && h >= 0.0,
                "BUG #18 WITNESS: a line_height({lh}) Text must paint a \
                 finite non-negative height; got {h}"
            );
        }
    });
}

#[test]
fn nan_and_zero_line_height_both_collapse_to_natural_metrics() {
    on_main(|| {
        let natural = painted_height(&text(BODY).font_size(FONT));
        let nan_h = painted_height(&text(BODY).font_size(FONT).line_height(f32::NAN));
        let zero_h = painted_height(&text(BODY).font_size(FONT).line_height(0.0));
        assert!(
            natural.is_finite() && natural > 0.0,
            "harness sanity: natural-metrics height must be finite-positive; \
             got {natural}"
        );
        // Both rejected → natural metrics. They do NOT cross-serve each
        // other's garbage; both equal the no-override height.
        assert!(
            (nan_h - natural).abs() <= 0.5,
            "BUG #18 WITNESS: line_height(NaN) must collapse to natural \
             metrics ({natural}px), got {nan_h}px"
        );
        assert!(
            (zero_h - natural).abs() <= 0.5,
            "BUG #18 WITNESS: line_height(0.0) must collapse to natural \
             metrics ({natural}px), got {zero_h}px"
        );
        // And a finite override DOES change the height — proving the reject is
        // not just "ignore all line-heights".
        let respaced = painted_height(&text(BODY).font_size(FONT).line_height(2.0));
        assert!(
            respaced > natural + 1.0,
            "harness sanity: a finite line_height(2.0) must still re-space \
             (height {respaced} > natural {natural})"
        );
    });
}
