//! Phase 6.3 **Dial** — finding **S5** band-aid-immune RED→GREEN regression
//! witness: the rotary **indicator mark must stay strictly inside the dial's
//! layout bounds** at every value across the sweep.
//!
//! # The bug (Sonata dogfood finding S5 — "arc/knob drew slightly outside its
//!   box and got clipped")
//!
//! `Dial::geometry` insets the indicator ring by `TRACK_THICKNESS` (== the
//! indicator's own half-extent, since `indicator_len = TRACK_THICKNESS * 2`),
//! so the indicator's OUTER edge lands at `radius + indicator_len/2 ==
//! diameter/2` — i.e. EXACTLY the centered-square (== layout-bounds) edge, a
//! **0px** margin. The anti-aliased / rounded outer edge then bleeds past the
//! box and is clipped by the parent/window.
//!
//! The worst clipping is NOT at `value == min` / `value == max` — those land on
//! the 135° / 45° diagonals, where the indicator projects only `radius/√2` per
//! axis and clears the box with room to spare. It is at the AXIS-ALIGNED sweep
//! positions θ ∈ {180°, 270°, 360°} — reached at the INTERIOR fractions
//! {≈0.167, 0.5, ≈0.833} — where `cos θ` or `sin θ` is ±1 and the indicator
//! projects the full `radius + indicator_len/2` onto one axis, touching the box
//! edge. So this witness SWEEPS the whole value domain (endpoints AND those
//! interior extremes) and asserts a strictly-positive margin on EVERY side at
//! EVERY value — a min/max-only check would be falsely GREEN at HEAD.
//!
//! # Band-aid immunity / AP#18
//!
//! - The assertion reads the REAL recorded indicator `fill_rrect` geometry from
//!   a `MockPainter` driven through the production `Renderable::paint` path (NO
//!   __test-support seam — so this runs under the crate's DEFAULT feature set and
//!   is visible to the plain `cargo nextest run -p openapp-widgets` gate, unlike
//!   the `#![cfg(feature = "__test-support")]` hardening battery).
//! - It requires a margin `>= MIN_MARGIN` (0.5px), not merely `> 0`, so a
//!   sub-pixel epsilon nudge is not a passing "fix" — a genuine ~1px reserve is
//!   required (defeating the anti-alias/rounded-corner bleed the finding names).
//! - Reverting the `geometry` radius inset back to `diameter/2 - TRACK_THICKNESS`
//!   drops the axis-extreme margin to 0 → this witness re-REDs (proven by the
//!   card's AP#18 revert-replay).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Registry: Sonata example findings S1–S7 (S5 = Dial indicator clip). Harness
//! mirrors `dial_indicator_angle_pixel_behavioral.rs` (on_main, with_primed_prefs,
//! paint_into_mock, MockPainter largest-fill-rect == indicator).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::dial;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// The dial's intrinsic `DEFAULT_DIAMETER` (private in `dial.rs`). Painting into
/// a bounds rect of EXACTLY this size makes the dial's centered geometry square
/// coincide with the layout bounds — the tightest case, where an indicator that
/// reaches the square edge is clipped by the box (the S5 reproduction). A larger
/// bounds would center a smaller square inside it and hide the defect.
const DIAMETER: f32 = 64.0;

/// The minimum strictly-positive margin (logical px) the indicator's outer edge
/// must keep from every side of the layout bounds. 0.5px is comfortably below
/// the ~1px reserve a correct fix provides, yet well above the 0px HEAD margin —
/// so a sub-pixel epsilon band-aid does NOT pass.
const MIN_MARGIN: f32 = 0.5;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked `SignalScope` so its cached thread-local handle's owning
/// scope never drops — `Dial::paint` reads
/// `AccessibilityPreferences::signal().get()`. Mirrors the
/// `dial_indicator_angle_pixel_behavioral.rs` helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The layout bounds the dial paints into: a `DIAMETER`-square at a NON-zero
/// origin (so the margin math is verified relative to `bounds.origin`, not a
/// hard-coded `(0, 0)`).
fn dial_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: DIAMETER,
            height: DIAMETER,
        },
    }
}

/// The indicator is the LARGEST recorded fill rect (`indicator_len =
/// 2*TRACK_THICKNESS`, area 4× a dim `TRACK_THICKNESS`-square track blade), so a
/// max-by-area pick is unambiguous.
fn indicator_rect(mock: &MockPainter) -> Option<Rect> {
    mock.rect_fill_calls().map(|(r, _)| r).max_by(|a, b| {
        (a.size.width * a.size.height)
            .partial_cmp(&(b.size.width * b.size.height))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

#[test]
fn p63_dial_indicator_stays_within_layout_bounds_across_the_sweep() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = dial_bounds();
                // range(0, 1) so `value == fraction` — value 0.5 is θ=270° (top,
                // sinθ=-1), value 1/6 is θ=180° (left, cosθ=-1), value 5/6 is
                // θ=360° (right, cosθ=+1): the three axis-aligned worst cases.
                let value = Signal::<f32>::new(0.0);
                let mut d = dial(value.clone()).range(0.0, 1.0);

                // The endpoints (min/max) AND the interior axis extremes, plus a
                // dense sweep so nothing between is missed.
                let mut samples: Vec<f32> = vec![0.0, 1.0, 1.0 / 6.0, 0.5, 5.0 / 6.0];
                for i in 0..=40 {
                    samples.push(i as f32 / 40.0);
                }

                let left = bounds.origin.x;
                let top = bounds.origin.y;
                let right = bounds.origin.x + bounds.size.width;
                let bottom = bounds.origin.y + bounds.size.height;

                // Card `w5-57`: `d` is bound once; each sample re-prepares it.
                let mut d_geo = crate::common::FixtureGeometry::default();
                for &v in &samples {
                    value.set(v);
                    d_geo.prepare(&mut d, bounds);
                    let mock = paint_into_mock(&d, bounds);
                    let ind = indicator_rect(&mock).unwrap_or_else(|| {
                        panic!("S5: paint at value {v} recorded no indicator fill_rrect")
                    });

                    let m_left = ind.origin.x - left;
                    let m_top = ind.origin.y - top;
                    let m_right = right - (ind.origin.x + ind.size.width);
                    let m_bottom = bottom - (ind.origin.y + ind.size.height);

                    for (side, margin) in [
                        ("left", m_left),
                        ("top", m_top),
                        ("right", m_right),
                        ("bottom", m_bottom),
                    ] {
                        assert!(
                            margin >= MIN_MARGIN,
                            "S5 (Dial indicator clipped): at value {v} the indicator \
                             fill_rrect {ind:?} sits only {margin:.4}px from the {side} edge of \
                             the layout bounds {bounds:?} (need >= {MIN_MARGIN}px). The ring \
                             radius must be inset by the INDICATOR half-extent + a positive \
                             margin so the anti-aliased/rounded outer edge stays inside the box. \
                             AP#18: reverting the geometry inset to `diameter/2 - TRACK_THICKNESS` \
                             re-REDs this (0px margin at the θ∈{{180°,270°,360°}} sweep positions)."
                        );
                    }
                }
            });
        });
    });
}
