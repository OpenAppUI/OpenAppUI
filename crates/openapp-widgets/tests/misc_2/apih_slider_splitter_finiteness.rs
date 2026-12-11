//! **public-widget-API airtight — CARD-2 (slider / splitter finiteness).**
//!
//! Two sibling slider-family / layout-container widgets leak NON-FINITE
//! geometry from a hostile / computed caller signal, unlike every guarded
//! sibling (`Dial::fraction_of` / `Dial::clamp_quantize`,
//! `RangeSlider::ordered_clamped`):
//!
//! - **Slider** binds a caller-OWNED `Signal<f32>`. A `NaN` value (`NaN`
//!   survives `f32::clamp`) flows through `fraction_of` into the thumb
//!   center + filled-track width → the MockPainter/capture op-stream
//!   receives `NaN` geometry. A `NaN` tick position does the same to the
//!   tick-dot circle. An `Inf` step makes `0.0 * Inf == NaN` in
//!   `clamp_quantize`'s quantize arm → a `NaN` is WRITTEN back into the
//!   caller's bound signal.
//! - **Splitter**'s `weights_clamped` floors negatives / neutralizes `NaN`
//!   via `.max(0.0)`, but `+Inf.max(0.0) == +Inf` SURVIVES → `slack *
//!   Inf / Inf == NaN` → a `NaN` pane extent / rect escapes the layout.
//!
//! Observables are REAL (band-aid-immune): the captured painter op-stream
//! (fill_rrect rects + fill_circle centers/radii), the caller's bound
//! `Signal<f32>` read back via `peek()`, and the connected-solve
//! `WidgetBounds` rects.
//!
//! AP#18: reverting the `is_finite` guard in `Slider::fraction_of`, the
//! `step.is_finite()` gate in `Slider::clamp_quantize`, or the per-weight
//! finitize in `Splitter::weights_clamped` re-REDs the matching witness.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{Orientation, Slider, Splitter};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

// ─── Geometry-capturing painter — records fill_rrect / fill_rect rects AND
//     fill_circle centers/radii (the thumb + tick dots the shared
//     `MockPainter` collapses to `PaintCall::Other`, discarding their
//     coordinates — so a NaN thumb/tick center would be INVISIBLE there). ──

#[derive(Default)]
struct GeomCapture {
    /// Every filled/stroked rect the widget drew (track, filled track,
    /// focus ring). A NaN width/x lands here.
    rects: Vec<Rect>,
    /// Every circle (thumb + tick dots) as `(center, radius)`.
    circles: Vec<(Point, f32)>,
}

impl openapp_paint::PainterSealForTest for GeomCapture {}
impl Painter for GeomCapture {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
    ) {
        self.rects.push(rect);
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rects.push(rect);
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        self.rects.push(rect);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
        self.rects.push(rect);
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        _: &Paint,
    ) {
        self.circles.push((center, radius));
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

fn rect_finite<S>(r: &openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

/// Paint a `Slider` into a fresh [`GeomCapture`] under a stand-alone
/// arena (mirrors `common::paint_into_mock`, but the capture painter keeps
/// the circle coordinates the shared mock discards).
fn capture_slider(slider: &Slider, bounds: Rect) -> (GeomCapture, common::FixtureGeometry) {
    // One retained authority through this capture and subsequent input calls.
    let theme = std::rc::Rc::new(openapp_style::Theme::light());
    let mut geometry = common::FixtureGeometry::default();
    geometry.publish_with_theme(
        slider,
        bounds,
        openapp_style::ComputedStyle::from_theme(&theme),
        theme.clone(),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(slider),
    );
    common::refresh_widget_geometry(slider, bounds);
    let mut painter = GeomCapture::default();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = common::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    geometry.paint_body(&mut ctx, slider);
    drop(ctx);
    (painter, geometry)
}

fn assert_slider_geometry_finite(cap: &GeomCapture, note: &str) {
    for r in &cap.rects {
        assert!(
            rect_finite(r),
            "{note}: a Slider painted a NON-FINITE rect {r:?} \
             (AP#18: Slider::fraction_of is_finite guard reverted)"
        );
    }
    for (c, radius) in &cap.circles {
        assert!(
            c.x.is_finite() && c.y.is_finite() && radius.is_finite(),
            "{note}: a Slider painted a NON-FINITE circle center/radius \
             ({c:?}, r={radius}) (AP#18: fraction_of is_finite guard reverted)"
        );
    }
    assert!(
        !cap.rects.is_empty() || !cap.circles.is_empty(),
        "{note}: the slider must paint something (sanity)"
    );
}

const SLIDER_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 32.0,
    },
};

// ─────────────────────────── Slider witnesses ─────────────────────────

/// A `NaN` on the caller-owned value signal must NOT paint NaN thumb
/// center / filled-track width.
#[test]
fn slider_nan_value_paints_finite_geometry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(f32::NAN);
            let slider = Slider::new(value).range(0.0, 1.0);
            let (cap, _geometry) = capture_slider(&slider, SLIDER_BOUNDS);
            assert_slider_geometry_finite(&cap, "NaN value");
        });
    });
}

/// A `NaN` tick position must NOT paint a NaN-centered tick dot (the value
/// is finite here, so ONLY the tick path can leak — this is the arm the
/// filled-track FillRrect witness cannot catch).
#[test]
fn slider_nan_tick_paints_finite_geometry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(0.5_f32);
            let slider = Slider::new(value)
                .range(0.0, 1.0)
                .ticks(vec![0.25, f32::NAN, 0.75]);
            let (cap, _geometry) = capture_slider(&slider, SLIDER_BOUNDS);
            assert_slider_geometry_finite(&cap, "NaN tick");
        });
    });
}

/// An `Inf` step must NOT write a `NaN` back into the caller's bound signal
/// when the keyboard step arm quantizes (`0.0 * Inf == NaN`).
#[test]
fn slider_inf_step_never_writes_nan_to_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(0.5_f32);
            let slider = Slider::new(value.clone())
                .range(0.0, 1.0)
                .step(f32::INFINITY);
            // Drive the SAME production step_by path the keyboard arm uses.
            slider.step_by_for_test(1);
            let after_up = value.peek();
            assert!(
                after_up.is_finite(),
                "an Inf step wrote a NON-FINITE value {after_up} into the \
                 caller signal (AP#18: clamp_quantize step.is_finite() gate reverted)"
            );
            slider.step_by_for_test(-1);
            let after_down = value.peek();
            assert!(
                after_down.is_finite(),
                "an Inf step (decrement) wrote a NON-FINITE value {after_down} \
                 into the caller signal"
            );
        });
    });
}

/// A `NaN` seed combined with an `Inf` step: paint stays finite AND a step
/// never poisons the signal.
#[test]
fn slider_nan_value_inf_step_stays_finite() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(f32::NAN);
            let slider = Slider::new(value.clone())
                .range(0.0, 1.0)
                .step(f32::INFINITY);
            let (cap, _geometry) = capture_slider(&slider, SLIDER_BOUNDS);
            assert_slider_geometry_finite(&cap, "NaN value + Inf step");
            slider.step_by_for_test(1);
            assert!(
                value.peek().is_finite(),
                "a step off a NaN seed with an Inf step poisoned the signal: {}",
                value.peek()
            );
        });
    });
}

// ────────────────────────── Splitter witnesses ────────────────────────

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Build a `Splitter` inside a phase7.3 build session (the panes adopt
/// their children only under an ambient build arena) then solve its rects
/// through the PUBLIC `compute_split_rects` API (the surface DevTools'
/// `build_core_split_view` consumes directly).
fn solve_split_rects(
    weights: Vec<f32>,
    parent: Size,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> {
    let n = weights.len();
    let split = openapp_widget::build_arena::paint_build(|| {
        Splitter::new(n_panes(n))
            .orientation(Orientation::Horizontal)
            .sizes(Signal::new(weights))
    });
    split.compute_split_rects(parent)
}

/// A `+Inf` weight must NOT produce a `NaN` pane extent / rect: the
/// asymmetric `.max(0.0)` clamp neutralizes NaN + negatives but lets `+Inf`
/// survive → `slack * Inf / Inf == NaN`.
#[test]
fn splitter_inf_weight_solves_finite_nonneg_rects() {
    let rects = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            solve_split_rects(
                vec![1.0_f32, f32::INFINITY],
                Size {
                    width: 1000.0,
                    height: 300.0,
                },
            )
        })
    });
    assert_eq!(rects.len(), 2);
    for (i, r) in rects.iter().enumerate() {
        assert!(
            rect_finite(r),
            "pane {i} got a NON-FINITE rect {r:?} from a +Inf weight \
             (AP#18: weights_clamped per-weight finitize reverted)"
        );
        assert!(
            r.size.width >= -0.01 && r.size.height >= -0.01,
            "pane {i} got a NEGATIVE-extent rect {r:?}"
        );
    }
    // The finite pane must still receive real, non-degenerate width (the
    // +Inf pane is neutralized to 0 weight, so the finite pane takes the
    // whole content) — proves the fix DISTRIBUTES rather than zeroing all.
    let total: f32 = rects.iter().map(|r| r.size.width).sum();
    assert!(
        total > 500.0,
        "the finite pane must still receive real width; got total {total}"
    );
}

// ── Proptest: for ARBITRARY weights (incl NaN / ±Inf / negative), the
//    production `compute_split_rects` solve must return n FINITE,
//    NON-NEGATIVE extents summing to the content (within fp rounding). ──

fn weight_strategy() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        -1_000.0f32..1_000.0,
    ]
}

#[test]
fn prop_splitter_arbitrary_weights_solve_finite_nonneg() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 512,
            ..Config::default()
        });
        runner
            .run(
                &(
                    prop::collection::vec(weight_strategy(), 1..6),
                    50.0f32..2_000.0,
                ),
                |(weights, parent_w)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let n = weights.len();
                        let parent = Size {
                            width: parent_w,
                            height: 100.0,
                        };
                        let rects = solve_split_rects(weights.clone(), parent);
                        prop_assert_eq!(rects.len(), n);
                        let mut sum = 0.0_f32;
                        for (i, r) in rects.iter().enumerate() {
                            prop_assert!(
                                rect_finite(r),
                                "pane {} NON-FINITE rect {:?} for weights {:?}",
                                i,
                                r,
                                weights
                            );
                            prop_assert!(
                                r.size.width >= -0.01,
                                "pane {} NEGATIVE width {} for weights {:?}",
                                i,
                                r.size.width,
                                weights
                            );
                            sum += r.size.width;
                        }
                        // No gutters here → the extents sum to the full
                        // parent width (mins default 0, always proportional).
                        prop_assert!(
                            (sum - parent_w).abs() <= 1.0,
                            "extents sum {} != content {} for weights {:?}",
                            sum,
                            parent_w,
                            weights
                        );
                        Ok(())
                    })
                },
            )
            .expect("splitter arbitrary-weight finiteness property holds");
    });
}
