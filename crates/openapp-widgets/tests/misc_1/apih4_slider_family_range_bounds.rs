//! **public-widget-API airtight — Wave 4 MUTATION-KILL (slider-family
//! `range()` bounds channel).**
//!
//! Wave 2/3 drove hostile inputs through the slider family's *value* and
//! *step* channels, but every `range(min, max)` call in those files passes
//! FINITE bounds (`apih3_slider_family_value_channel::domain()` only ever
//! emits finite `(lo, hi)` pairs). The third public channel — the DOMAIN
//! itself — was therefore unpinned: deleting the `min.is_finite() &&
//! max.is_finite()` fallback in [`Slider::range`] (and its
//! [`Dial::range`] / [`RangeSlider::range`] twins) left the ENTIRE
//! workspace suite green.
//!
//! It is a real regression, not trivia: with the guard gone,
//! `Slider::range(f32::NAN, 10.0)` stores `min = 10.0`, `max = NaN` (the
//! `min <= max` swap is false for a `NaN` operand), so `fraction_of`'s
//! `span = max - min` is `NaN`, `((value - min) / span).clamp(0.0, 1.0)`
//! is `NaN` (a `NaN` self survives `f32::clamp` — only the BOUNDS are
//! asserted), and the thumb paints at `(NaN, y)`: the control renders
//! blank and every hit-test against it misses.
//!
//! Observables are band-aid-immune: the captured painter op-stream
//! (`fill_rrect` rects + `fill_circle` centers/radii — the coordinates the
//! shared `MockPainter` collapses to `PaintCall::Other`) and the caller's
//! bound `Signal` read back via `peek()`.
//!
//! AP#18: reverting the finiteness fallback in `Slider::range`
//! (`slider.rs`), `Dial::range` (`dial.rs`) or `RangeSlider::range`
//! (`range_slider.rs`) re-REDs the matching case here.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{Dial, RangeSlider, Slider};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Geometry-capturing painter (mirrors the Wave-2/3 `GeomCapture`) ────

#[derive(Default)]
struct GeomCapture {
    rects: Vec<Rect>,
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

fn rect_finite(r: &Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

fn capture(w: &dyn openapp_widget::Widget, bounds: Rect) -> (GeomCapture, common::FixtureGeometry) {
    // One retained authority through this capture and subsequent input calls.
    let theme = std::rc::Rc::new(openapp_style::Theme::light());
    let mut geometry = common::FixtureGeometry::default();
    geometry.publish_with_theme(
        w,
        bounds,
        openapp_style::ComputedStyle::from_theme(&theme),
        theme.clone(),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(w),
    );
    common::refresh_widget_geometry(w, bounds);
    let mut painter = GeomCapture::default();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = common::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    geometry.paint_body(&mut ctx, w);
    drop(ctx);
    (painter, geometry)
}

/// Assert every captured op is finite, and that the widget drew SOMETHING
/// (so a widget that silently painted nothing cannot vacuously pass).
fn assert_capture_finite(cap: &GeomCapture, note: &str) {
    for r in &cap.rects {
        assert!(
            rect_finite(r),
            "{note}: NON-FINITE rect {r:?} (AP#18: the range() finiteness \
             fallback was reverted)"
        );
    }
    for (c, radius) in &cap.circles {
        assert!(
            c.x.is_finite() && c.y.is_finite() && radius.is_finite(),
            "{note}: NON-FINITE circle center/radius ({c:?}, r={radius}) \
             (AP#18: the range() finiteness fallback was reverted)"
        );
    }
    assert!(
        !cap.rects.is_empty() || !cap.circles.is_empty(),
        "{note}: the widget must paint something (sanity)"
    );
}

const H_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 32.0,
    },
};
const DIAL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 64.0,
        height: 64.0,
    },
};

/// The four non-finite bound shapes a computed/hostile caller can hand a
/// `range()` builder, paired with a finite partner (both orders).
const NON_FINITE_DOMAINS: [(f32, f32); 8] = [
    (f32::NAN, 10.0),
    (10.0, f32::NAN),
    (f32::INFINITY, 10.0),
    (10.0, f32::INFINITY),
    (f32::NEG_INFINITY, 10.0),
    (10.0, f32::NEG_INFINITY),
    (f32::NAN, f32::NAN),
    (f32::NEG_INFINITY, f32::INFINITY),
];

// ───────────────────────────── Slider ──────────────────────────────────

#[test]
fn slider_non_finite_range_bounds_paint_finite_geometry() {
    on_main(|| {
        for (min, max) in NON_FINITE_DOMAINS {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let slider = Slider::new(value).range(min, max);
                let (cap, _geometry) = capture(&slider, H_BOUNDS);
                assert_capture_finite(&cap, &format!("Slider::range({min}, {max})"));
            });
        }
    });
}

#[test]
fn slider_non_finite_range_bounds_never_write_non_finite_value() {
    on_main(|| {
        for (min, max) in NON_FINITE_DOMAINS {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let slider = Slider::new(value.clone()).range(min, max);
                let (_, _geometry) = capture(&slider, H_BOUNDS);
                slider.drag_to_for_test(openapp_geo::space::Point::new(150.0, 16.0));
                let after_drag = value.peek();
                assert!(
                    after_drag.is_finite(),
                    "Slider::range({min}, {max}): a drag wrote NON-FINITE \
                     {after_drag} into the caller signal"
                );
                slider.step_by_for_test(1);
                let after_step = value.peek();
                assert!(
                    after_step.is_finite(),
                    "Slider::range({min}, {max}): a key step wrote NON-FINITE \
                     {after_step} into the caller signal"
                );
            });
        }
    });
}

// ────────────────────────────── Dial ───────────────────────────────────

#[test]
fn dial_non_finite_range_bounds_paint_finite_geometry() {
    on_main(|| {
        for (min, max) in NON_FINITE_DOMAINS {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let dial = Dial::new(value).range(min, max);
                let (cap, _geometry) = capture(&dial, DIAL_BOUNDS);
                assert_capture_finite(&cap, &format!("Dial::range({min}, {max})"));
            });
        }
    });
}

#[test]
fn dial_non_finite_range_bounds_never_write_non_finite_value() {
    on_main(|| {
        for (min, max) in NON_FINITE_DOMAINS {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let dial = Dial::new(value.clone()).range(min, max);
                let (_, _geometry) = capture(&dial, DIAL_BOUNDS);
                // Off-center press → a real angular resolve (not the
                // dead-zone no-op arm).
                dial.drag_to_for_test(openapp_geo::space::Point::new(58.0, 32.0));
                let after_drag = value.peek();
                assert!(
                    after_drag.is_finite(),
                    "Dial::range({min}, {max}): a drag wrote NON-FINITE \
                     {after_drag} into the caller signal"
                );
                dial.step_by_for_test(1);
                let after_step = value.peek();
                assert!(
                    after_step.is_finite(),
                    "Dial::range({min}, {max}): a key step wrote NON-FINITE \
                     {after_step} into the caller signal"
                );
            });
        }
    });
}

// ─────────────────────────── RangeSlider ───────────────────────────────

#[test]
fn range_slider_non_finite_range_bounds_paint_finite_and_stay_ordered() {
    on_main(|| {
        for (min, max) in NON_FINITE_DOMAINS {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new((0.25_f32, 0.75_f32));
                let rs = RangeSlider::new(value.clone()).range(min, max);
                let (cap, _geometry) = capture(&rs, H_BOUNDS);
                assert_capture_finite(&cap, &format!("RangeSlider::range({min}, {max})"));
                rs.drag_thumb_to_for_test(false, openapp_geo::space::Point::new(150.0, 16.0));
                let (lo, hi) = value.peek();
                assert!(
                    lo.is_finite() && hi.is_finite(),
                    "RangeSlider::range({min}, {max}): a drag wrote a NON-FINITE \
                     tuple ({lo}, {hi})"
                );
                assert!(
                    lo <= hi,
                    "RangeSlider::range({min}, {max}): the lo <= hi ordering \
                     invariant broke ({lo} > {hi})"
                );
            });
        }
    });
}

// ─────────────────── Property: arbitrary bound pairs ───────────────────

/// A hostile domain bound: the non-finite trio, the finite extremes, and an
/// ordinary finite band (so ordered / inverted / degenerate domains are all
/// reachable).
fn adversarial_bound() -> impl Strategy<Value = f32> {
    prop_oneof![
        4 => -1.0e3_f32..1.0e3_f32,
        1 => Just(f32::NAN),
        1 => Just(f32::INFINITY),
        1 => Just(f32::NEG_INFINITY),
        1 => Just(f32::MAX),
        1 => Just(f32::MIN),
    ]
}

#[test]
fn prop_slider_arbitrary_range_bounds_paint_finite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(adversarial_bound(), adversarial_bound(), -50.0_f32..50.0),
                |(min, max, value)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(value);
                        let slider = Slider::new(v).range(min, max);
                        let (cap, _geometry) = capture(&slider, H_BOUNDS);
                        for r in &cap.rects {
                            prop_assert!(rect_finite(r), "slider NON-FINITE rect {:?}", r);
                        }
                        for (c, radius) in &cap.circles {
                            prop_assert!(
                                c.x.is_finite() && c.y.is_finite() && radius.is_finite(),
                                "slider NON-FINITE circle ({:?}, r={})",
                                c,
                                radius
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("slider arbitrary-range-bounds paint finiteness holds");
    });
}
