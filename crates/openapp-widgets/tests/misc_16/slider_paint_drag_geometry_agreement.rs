//! **Slider paint↔drag track-geometry agreement (latent-bug witness).**
//!
//! A horizontal [`Slider`] with `.show_value(true)` paints its track inside a
//! shortened region: `Slider::paint` subtracts the numeric-readout reserve
//! (`computed.font_size * 3.5`) BEFORE the track inset, so the painted track is
//!
//! ```text
//!   avail_w   = bounds.width - readout_reserve
//!   track_len = avail_w - 2*TRACK_PAD
//!   thumb_x   = track_start + frac * track_len
//! ```
//!
//! But `Slider::drag_to` historically computed the horizontal travel from the
//! FULL width (`travel = bounds.width - 2*TRACK_PAD`), omitting the
//! `readout_reserve`. So with `.show_value(true)` a click/drag landing exactly
//! on the *painted* thumb resolved to a DIFFERENT value than the thumb depicts
//! — the value the user sees ≠ the value written. (Without `.show_value` the
//! reserve is `0`, so the two geometries already agreed.)
//!
//! These witnesses paint the slider, recover the painted thumb position from
//! the captured track rects, then drive the production `drag_to` path
//! (`drag_to_for_test`) at that exact painted x and assert the resulting value
//! matches the thumb's painted fraction. The `show_value(true)` arm is RED at
//! the buggy HEAD; the `show_value(false)` arm is the always-correct control.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `drag_to` fix (restoring `travel = bounds.width - 2*TRACK_PAD`
//! for the Horizontal arm, dropping the `readout_reserve` subtraction) drives
//! `drag_lands_on_painted_thumb_with_show_value` RED again — the drag maps the
//! painted thumb x to a smaller fraction than painted. The `show_value(false)`
//! control stays GREEN across the revert (reserve is 0 there).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{Orientation, Slider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A surface wide enough to comfortably fit a horizontal slider AND its readout
// (so the readout reserve is a meaningful fraction of the width — it must be,
// or the bug's magnitude collapses below tolerance).
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle's
/// owning scope never drops — `Slider::paint` reads
/// `AccessibilityPreferences::signal().get()`. Mirrors the
/// `slider_behavior.rs` helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The painted horizontal track geometry recovered from a `MockPainter`
/// capture: the track's left edge (`track_start`), its drawn length
/// (`track_len`), and the filled portion's width (`filled_w = frac *
/// track_len`). `Slider::paint` (Horizontal) emits two `fill_rrect` calls of
/// height `TRACK_THICKNESS (4.0)` sharing the same `origin.x` (= `track_start`,
/// the inset track left): first the FULL unfilled strip (`width = track_len`),
/// then the filled strip (`width = filled_w`). The thumb circle is a
/// `fill_circle` the mock does NOT record, so the painted thumb x is recovered
/// as `track_start + filled_w` (the thumb center sits at the end of the fill).
struct PaintedTrack {
    track_start: f32,
    track_len: f32,
    filled_w: f32,
}

impl PaintedTrack {
    /// The painted thumb-center x = where the fill ends along the inset track.
    fn thumb_x(&self) -> f32 {
        self.track_start + self.filled_w
    }
    /// The fraction the painted thumb depicts (0 at `min`, 1 at `max`).
    fn painted_frac(&self) -> f32 {
        self.filled_w / self.track_len
    }
}

/// Recover the painted horizontal track geometry from a slider paint capture.
/// The two track strips are the only ~4px-tall `fill_rrect`s; the taller /
/// shorter rects (focus ring, none here) are excluded by the thickness match.
fn painted_track(mock: &MockPainter) -> PaintedTrack {
    const TRACK_THICKNESS: f32 = 4.0;
    let strips: Vec<Rect> = mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { rect, .. } => Some(*rect),
            _ => None,
        })
        .filter(|r| (r.size.height - TRACK_THICKNESS).abs() < 1e-3)
        .collect();
    assert_eq!(
        strips.len(),
        2,
        "expected exactly two horizontal track strips (unfilled + filled) of \
         height {TRACK_THICKNESS}; got {strips:?}"
    );
    // The unfilled strip is the wider of the two (full track_len); the filled
    // strip is the narrower (frac * track_len). Both share origin.x.
    let (full, filled) = if strips[0].size.width >= strips[1].size.width {
        (strips[0], strips[1])
    } else {
        (strips[1], strips[0])
    };
    assert!(
        (full.origin.x - filled.origin.x).abs() < 1e-3,
        "the unfilled + filled strips must share the inset track left edge: \
         {full:?} vs {filled:?}"
    );
    PaintedTrack {
        track_start: full.origin.x,
        track_len: full.size.width,
        filled_w: filled.size.width,
    }
}

fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// RED witness — with `.show_value(true)`, a drag landing on the PAINTED thumb
//   must resolve to the value the thumb depicts. At the buggy HEAD, `drag_to`
//   maps the painted x off the FULL width (no readout reserve) → a smaller
//   fraction than painted → mismatch.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drag_lands_on_painted_thumb_with_show_value() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = surface_bounds();
                // Continuous slider (no `.step`) over 0..100 seeded at the
                // midpoint so the painted fraction is an exact, non-degenerate
                // 0.5 (away from both clamp ends, so the bug can't be masked by
                // a clamp at 0 or 1).
                let value = Signal::<f32>::new(50.0);
                let mut slider = Slider::new(value.clone())
                    .range(0.0, 100.0)
                    .orientation(Orientation::Horizontal)
                    .show_value(true);

                // Paint → recover the PAINTED thumb position from the track.
                let _geometry_slider_0 =
                    crate::common::prepare_widget_geometry(&mut slider, bounds);
                let mock = paint_into_mock(&slider, bounds);
                let track = painted_track(&mock);
                let painted_frac = track.painted_frac();
                let painted_thumb_x = track.thumb_x();

                // Sanity: the painted thumb depicts the seeded 0.5 fraction.
                assert!(
                    (painted_frac - 0.5).abs() < 1e-3,
                    "precondition: the painted thumb should sit at frac 0.5 for \
                     value=50/range 0..100. Got {painted_frac} (track {:?}..len \
                     {}).",
                    track.track_start,
                    track.track_len
                );

                // Drive the PRODUCTION drag path at the EXACT painted thumb x.
                // The cached bounds were populated by the paint above.
                let cy = bounds.origin.y + bounds.size.height * 0.5;
                slider.drag_to_for_test(openapp_geo::space::Point::new(painted_thumb_x, cy));
                let written = value.peek();
                let written_frac = (written - 0.0) / (100.0 - 0.0);

                assert!(
                    (written_frac - painted_frac).abs() < 1e-2,
                    "paint↔drag geometry MUST agree: a drag landing on the \
                     PAINTED thumb (x={painted_thumb_x:.3}, painted frac \
                     {painted_frac:.4}) wrote value {written} (frac \
                     {written_frac:.4}). With `.show_value(true)` the paint \
                     subtracts the readout reserve before the track but drag_to \
                     mapped off the FULL width, so the value written ≠ the value \
                     the thumb depicts. Δfrac = {:.4}.",
                    (written_frac - painted_frac).abs()
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Control — WITHOUT `.show_value`, the readout reserve is 0, so paint and drag
//   geometry already agree. This arm proves the fix doesn't regress the
//   no-readout path and that the witness mechanism is sound (it passes here at
//   the buggy HEAD).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drag_lands_on_painted_thumb_without_show_value() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = surface_bounds();
                let value = Signal::<f32>::new(50.0);
                let mut slider = Slider::new(value.clone())
                    .range(0.0, 100.0)
                    .orientation(Orientation::Horizontal)
                    .show_value(false);

                let _geometry_slider_1 =
                    crate::common::prepare_widget_geometry(&mut slider, bounds);
                let mock = paint_into_mock(&slider, bounds);
                let track = painted_track(&mock);
                let painted_frac = track.painted_frac();
                let painted_thumb_x = track.thumb_x();

                assert!(
                    (painted_frac - 0.5).abs() < 1e-3,
                    "precondition: painted thumb at frac 0.5 (value=50). Got \
                     {painted_frac}."
                );

                let cy = bounds.origin.y + bounds.size.height * 0.5;
                slider.drag_to_for_test(openapp_geo::space::Point::new(painted_thumb_x, cy));
                let written = value.peek();
                let written_frac = written / 100.0;

                assert!(
                    (written_frac - painted_frac).abs() < 1e-2,
                    "no-readout control: paint↔drag must agree (reserve=0). \
                     painted frac {painted_frac:.4}, written frac \
                     {written_frac:.4}."
                );
            });
        });
    });
}
