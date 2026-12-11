//! **public-widget-API airtight — Wave 3 COVERAGE (slider-family value
//! channel).**
//!
//! Every widget in the slider family binds a *caller-owned* value
//! `Signal` the consumer can transiently drive to a NON-FINITE value
//! (`NaN` / `±Inf` / a subnormal) — either directly (a poisoned bound
//! signal) or through a hostile builder input (`+Inf` `step`, a `NaN`
//! tick, an inverted / all-`NaN` range tuple). The Wave-2 witness
//! (`apih_slider_splitter_finiteness.rs`) pinned the FIXED-case leaks for
//! `Slider` + `Splitter` only. This file closes the family-wide gap the
//! hunt flagged as under-audited: it drives the SAME hostile inputs
//! through **all four** value-channel widgets — `Slider`, `Dial`,
//! `RangeSlider`, `ProgressBar` — as PROPERTY tests over arbitrary
//! adversarial `f32`, asserting the family-uniform invariants:
//!
//!   * **totality / no-panic + always-finite paint** — for ANY value,
//!     range, step and ticks, the captured painter op-stream (the
//!     `fill_rrect` / `fill_rect` / `fill_circle` geometry the fraction
//!     mapping feeds) is entirely finite. A `NaN`/`Inf` fraction would
//!     paint a thumb / indicator / fill at `(NaN, y)` and silently vanish.
//!   * **the caller signal is never written non-finite** — no drag / step
//!     / key sequence (incl. an `+Inf` step whose quantize arm computes
//!     `0.0 * Inf == NaN`) leaves a non-finite value in the bound signal,
//!     read back via `peek()`.
//!   * **RangeSlider `lo <= hi`** — the dual-thumb ordering invariant is
//!     preserved (and both halves stay finite) under ANY drag / key-step
//!     sequence from ANY seed tuple.
//!   * **fraction mapping is monotone** for finite inputs — a larger value
//!     paints its thumb no further left (Slider linear-x observable).
//!   * **quantization is idempotent** — dragging to the SAME pointer twice
//!     writes the SAME signal value (no drift).
//!   * **bounds-containment** — the ProgressBar determinate fill stays
//!     horizontally inside its track for any progress.
//!
//! Observables are band-aid-immune: the captured painter op-stream
//! (coordinates the shared `MockPainter` collapses to `PaintCall::Other`
//! are kept here), and the caller's bound `Signal` read back via `peek()`.
//! Reverting any per-widget finitize guard (`fraction_of`'s `is_finite`
//! gate, `clamp_quantize`'s `step.is_finite()` gate, `ordered_clamped`'s
//! `NaN → min`, ProgressBar's paint `is_finite` fallback) re-REDs the
//! matching property.
//!
//! The pure fraction/quantize math is FFI-free; the invariants here are
//! miri-viable in principle, but the paint path pulls the (non-miri)
//! `PaintCtx`/arena machinery, so these run as ordinary nextest cases.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{Dial, ProgressBar, RangeSlider, Slider};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Geometry-capturing painter — records fill_rrect / fill_rect /
//     stroke_rect rects AND fill_circle centers/radii (the thumb /
//     indicator / tick dots the shared `MockPainter` collapses to
//     `PaintCall::Other`, discarding their coordinates — so a NaN center
//     would be INVISIBLE there). Mirrors the Wave-2 `GeomCapture`. ──

#[derive(Default)]
struct GeomCapture {
    /// Every filled/stroked rect the widget drew (track, filled track,
    /// indicator blade, focus ring). A NaN width/x lands here.
    rects: Vec<Rect>,
    /// Every circle (thumb + tick dots) as `(center, radius)`.
    circles: Vec<(Point, f32)>,
    rounded_rects: Vec<(Rect, f32)>,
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
        radius: f32,
        _: &Paint,
    ) {
        self.rects.push(rect);
        self.rounded_rects.push((rect, radius));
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

/// Prepare and paint a widget into a fresh [`GeomCapture`] under a stand-alone
/// arena (mirrors `common::paint_into_mock`, but the capture painter keeps
/// the circle/indicator coordinates the shared mock discards). Returns the
/// capture so the caller can assert finiteness / containment / monotonicity.
fn capture(
    fixture: &mut common::FixtureGeometry,
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
) -> GeomCapture {
    // The caller retains one authority across preparation, captures and input.
    let theme = std::rc::Rc::new(openapp_style::Theme::light());
    let style = openapp_style::ComputedStyle::from_theme(&theme);
    fixture.publish_with_theme(
        w,
        bounds,
        style,
        theme.clone(),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(w),
    );
    common::refresh_widget_geometry(w, bounds);
    let mut painter = GeomCapture::default();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = common::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    fixture.paint(&mut ctx, w);
    drop(ctx);
    painter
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
const PROG_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 8.0,
    },
};

// ─── Adversarial input strategies ──────────────────────────────────────

/// A hostile `f32`: the non-finite trio, ±0, both subnormal edges, the
/// finite extremes, and an ordinary finite band.
fn adversarial_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        4  => -1.0e6_f32..1.0e6_f32,
        1  => Just(f32::NAN),
        1  => Just(f32::INFINITY),
        1  => Just(f32::NEG_INFINITY),
        1  => Just(0.0_f32),
        1  => Just(-0.0_f32),
        1  => Just(f32::MIN_POSITIVE),        // smallest normal
        1  => Just(f32::from_bits(1)),        // smallest subnormal
        1  => Just(f32::MAX),
        1  => Just(f32::MIN),
    ]
}

/// A hostile `step`: zero, negative, the non-finite pair, and a finite
/// positive band. `+Inf` is the one that makes `clamp_quantize`'s
/// `0.0 * Inf == NaN` — the arm the `step.is_finite()` gate guards.
fn finite_band(low: f32, high: f32) -> impl Strategy<Value = f32> {
    // Finite IEEE-754 ranks are ordered, covering every float in [low, high).
    let rank = |value: f32| {
        let bits = value.to_bits();
        if bits & 0x8000_0000 != 0 {
            !bits
        } else {
            bits ^ 0x8000_0000
        }
    };
    (rank(low)..rank(high)).prop_map(|rank| {
        f32::from_bits(if rank & 0x8000_0000 != 0 {
            rank ^ 0x8000_0000
        } else {
            !rank
        })
    })
}

fn adversarial_step() -> impl Strategy<Value = f32> {
    prop_oneof![
        3 => finite_band(0.001, 50.0),
        1 => Just(0.0_f32),
        1 => Just(-1.0_f32),
        1 => Just(f32::INFINITY),
        1 => Just(f32::NAN),
    ]
}

/// A finite `(min, max)` domain — mostly well-ordered with a real span,
/// plus degenerate (`span == 0`) and inverted arms so `range()`'s
/// finitize+order path is exercised.
fn domain() -> impl Strategy<Value = (f32, f32)> {
    prop_oneof![
        6 => (-100.0_f32..100.0, 0.0_f32..200.0).prop_map(|(lo, span)| (lo, lo + span)),
        1 => (-100.0_f32..100.0).prop_map(|lo| (lo, lo)), // degenerate span
        1 => (-100.0_f32..100.0, 0.0_f32..200.0).prop_map(|(lo, span)| (lo + span, lo)), // inverted
    ]
}

/// A pointer somewhere in/around the horizontal track (incl. off-track so
/// the fraction clamp is exercised).
fn h_pointer() -> impl Strategy<Value = Point> {
    (finite_band(-50.0, 250.0), finite_band(-10.0, 42.0))
        .prop_map(|(x, y)| openapp_geo::space::Point::new(x, y))
}
fn h_local_pointer() -> impl Strategy<Value = openapp_geo::space::Point<openapp_geo::space::Local>>
{
    (finite_band(-50.0, 250.0), finite_band(-10.0, 42.0))
        .prop_map(|(x, y)| openapp_geo::space::Point::new(x, y))
}

fn cfg(cases: u32) -> Config {
    Config {
        cases,
        ..Config::default()
    }
}

// ═══════════════════════════════ Slider ════════════════════════════════

/// **totality:** any value × domain × step × ticks paints finite geometry.
/// (Wave-2 pinned only the fixed NaN-value / NaN-tick / Inf-step cases.)
#[test]
fn prop_slider_arbitrary_paints_finite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(
                    adversarial_f32(),
                    domain(),
                    adversarial_step(),
                    prop::collection::vec(adversarial_f32(), 0..4),
                ),
                |(value, (min, max), step, ticks)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(value);
                        let slider = Slider::new(v).range(min, max).step(step).ticks(ticks);
                        let mut fixture = common::FixtureGeometry::default();
                        let cap = capture(&mut fixture, &slider, H_BOUNDS);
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
            .expect("slider arbitrary-input paint finiteness holds");
    });
}

/// **signal-finiteness:** no drag / step sequence (incl. an `+Inf` step)
/// leaves a non-finite value in the caller's bound signal.
#[test]
fn prop_slider_interaction_never_writes_nonfinite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(
                    adversarial_f32(),
                    domain(),
                    adversarial_step(),
                    prop::collection::vec((0i32..3, h_pointer()), 0..6),
                ),
                |(seed, (min, max), step, ops)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(seed);
                        let slider = Slider::new(v.clone()).range(min, max).step(step);
                        // Paint once so `cached_bounds` is populated for drag.
                        let mut fixture = common::FixtureGeometry::default();
                        let _ = capture(&mut fixture, &slider, H_BOUNDS);
                        for (kind, pos) in ops {
                            match kind {
                                0 => slider.drag_to_for_test(pos),
                                1 => slider.step_by_for_test(1),
                                _ => slider.step_by_for_test(-1),
                            }
                            let now = v.peek();
                            prop_assert!(
                                now.is_finite(),
                                "slider wrote NON-FINITE {} (seed {}, step {})",
                                now,
                                seed,
                                step
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("slider interaction signal-finiteness holds");
    });
}

/// **fraction mapping monotone:** for two finite in-domain values `lo <=
/// hi`, the painted thumb center-x for `hi` is never left of `lo`'s. A
/// no-tick slider paints exactly one circle (the thumb), so `circles[0]`
/// is unambiguous.
#[test]
fn prop_slider_fraction_mapping_monotone() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(384));
        runner
            .run(
                &(0.0_f32..100.0, 0.0_f32..100.0, 1.0_f32..200.0),
                |(a, b, span)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let (lo, hi) = (a.min(b), a.max(b));
                        let thumb_x = |val: f32| -> f32 {
                            let v = Signal::new(val);
                            // No ticks or readout; the primary thumb has the stock 16px silhouette.
                            let s = Slider::new(v).range(0.0, span);
                            let mut fixture = common::FixtureGeometry::default();
                            let cap = capture(&mut fixture, &s, H_BOUNDS);
                            // The primary 16px disc now uses the shared rounded-
                            // rectangle surface sequence; the 4px rails cannot
                            // satisfy this geometry discriminator.
                            let thumbs: Vec<_> = cap
                                .rounded_rects
                                .iter()
                                .filter(|(r, radius)| {
                                    r.size
                                        == (Size {
                                            width: 16.0,
                                            height: 16.0,
                                        })
                                        && *radius == 8.0
                                })
                                .collect();
                            assert_eq!(thumbs.len(), 1, "one actual primary thumb surface");
                            thumbs[0].0.origin.x + 8.0
                        };
                        let x_lo = thumb_x(lo);
                        let x_hi = thumb_x(hi);
                        prop_assert!(
                            x_hi >= x_lo - 0.5,
                            "thumb-x non-monotone: value {} → x {}, value {} → x {}",
                            lo,
                            x_lo,
                            hi,
                            x_hi
                        );
                        Ok(())
                    })
                },
            )
            .expect("slider fraction-mapping monotonicity holds");
    });
}

/// **quantization idempotence:** dragging to the SAME pointer twice writes
/// the SAME signal value — the clamp+quantize resolve is a fixpoint, so a
/// no-op second drag never drifts the caller signal.
#[test]
fn prop_slider_drag_is_idempotent() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(384));
        runner
            .run(
                &(finite_band(1.0, 200.0), adversarial_step(), h_pointer()),
                |(span, step, pos)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(0.0_f32);
                        let s = Slider::new(v.clone()).range(0.0, span).step(step);
                        let mut fixture = common::FixtureGeometry::default();
                        let _ = capture(&mut fixture, &s, H_BOUNDS);
                        s.drag_to_for_test(pos);
                        let first = v.peek();
                        s.drag_to_for_test(pos);
                        let second = v.peek();
                        prop_assert_eq!(
                            first.to_bits(),
                            second.to_bits(),
                            "idempotent drag drifted: {} -> {}",
                            first,
                            second
                        );
                        Ok(())
                    })
                },
            )
            .expect("slider drag idempotence holds");
    });
}

// ═══════════════════════════════ Dial ══════════════════════════════════

/// **totality:** any value × domain × step paints finite indicator +
/// track geometry (the `fraction_of` → indicator-angle path).
#[test]
fn prop_dial_arbitrary_paints_finite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(adversarial_f32(), domain(), adversarial_step()),
                |(value, (min, max), step)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(value);
                        let dial = Dial::new(v).range(min, max).step(step);
                        let mut fixture = common::FixtureGeometry::default();
                        let cap = capture(&mut fixture, &dial, DIAL_BOUNDS);
                        for r in &cap.rects {
                            prop_assert!(rect_finite(r), "dial NON-FINITE rect {:?}", r);
                        }
                        for (c, radius) in &cap.circles {
                            prop_assert!(
                                c.x.is_finite() && c.y.is_finite() && radius.is_finite(),
                                "dial NON-FINITE circle ({:?}, r={})",
                                c,
                                radius
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("dial arbitrary-input paint finiteness holds");
    });
}

/// **signal-finiteness:** no angular drag / key-step sequence (incl. an
/// `+Inf` step) leaves a non-finite value in the caller's bound signal.
#[test]
fn prop_dial_interaction_never_writes_nonfinite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(
                    adversarial_f32(),
                    domain(),
                    adversarial_step(),
                    prop::collection::vec((0i32..3, -10.0_f32..74.0, -10.0_f32..74.0), 0..6),
                ),
                |(seed, (min, max), step, ops)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new(seed);
                        let dial = Dial::new(v.clone()).range(min, max).step(step);
                        let mut fixture = common::FixtureGeometry::default();
                        let _ = capture(&mut fixture, &dial, DIAL_BOUNDS);
                        for (kind, px, py) in ops {
                            match kind {
                                0 => dial.drag_to_for_test(openapp_geo::space::Point::new(px, py)),
                                1 => dial.step_by_for_test(1),
                                _ => dial.step_by_for_test(-1),
                            }
                            let now = v.peek();
                            prop_assert!(
                                now.is_finite(),
                                "dial wrote NON-FINITE {} (seed {}, step {})",
                                now,
                                seed,
                                step
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("dial interaction signal-finiteness holds");
    });
}

/// **DISCOVERED-DEFECT regression (Dial dead-zone).** A dead-center press
/// on a `NaN`-seeded dial must HEAL the caller's bound signal to a finite
/// in-domain value — NOT echo the `NaN` straight back. The
/// `angular_value_at` dead-zone returned `self.value.peek()` verbatim; a
/// `NaN` current value then slipped past `write_value`'s no-op guard
/// (`NaN == NaN` is `false`), so the dial performed a SPURIOUS `set(NaN)` +
/// `on_change(NaN)` — unlike every sibling, whose interactions all route
/// through `clamp_quantize`.
///
/// **AP#18 load-bearing:** reverting the dead-zone `clamp_quantize`
/// finitize (back to `return self.value.peek();`) re-REDs this witness.
#[test]
fn dial_dead_zone_press_heals_nan_seed_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let v = Signal::new(f32::NAN);
            let mut dial = Dial::new(v.clone()).range(0.0, 100.0);
            // Since b46801d00 the dial centre + radius live in `prepared_dial`,
            // set only by `prepare_geometry` (never by paint): bind/prepare the
            // detached fixture the sanctioned way, then paint once.
            let mut fixture = common::FixtureGeometry::default();
            fixture.prepare(&mut dial, DIAL_BOUNDS);
            let _ = capture(&mut fixture, &dial, DIAL_BOUNDS);
            // Press the EXACT center of the 64×64 dial — inside the atan2
            // dead-zone, the arm that echoes the current value.
            dial.drag_to_for_test(openapp_geo::space::Point::new(32.0, 32.0));
            let after = v.peek();
            assert!(
                after.is_finite(),
                "dead-zone press on a NaN-seeded dial left the caller signal \
                 NON-FINITE ({after}) — AP#18: angular_value_at dead-zone \
                 finitize guard reverted"
            );
            // Healed to the domain low, matching fraction_of / clamp_quantize.
            assert_eq!(after, 0.0, "NaN must heal to min, not an arbitrary value");
        });
    });
}

/// **Companion (fix does NOT over-quantize).** A dead-zone press on a
/// FINITE current value must stay an EXACT no-op — no signal drift, no
/// `on_change`, even when a `step` grid is set (the value is NOT snapped by
/// the dead-zone). Guards against an over-eager fix that ran
/// `clamp_quantize` unconditionally in the dead-zone.
#[test]
fn dial_dead_zone_press_is_exact_noop_for_finite_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 37.0 is OFF the step-10 grid — an unconditional clamp_quantize
            // in the dead-zone would SNAP it to 40 and write the bound Signal.
            let v = Signal::new(37.0_f32);
            let (fired, _watch) = common::count_changes(&v);
            let mut dial = Dial::new(v.clone()).range(0.0, 100.0).step(10.0);
            let mut fixture = common::FixtureGeometry::default();
            fixture.prepare(&mut dial, DIAL_BOUNDS);
            let _ = capture(&mut fixture, &dial, DIAL_BOUNDS);
            dial.drag_to_for_test(openapp_geo::space::Point::new(32.0, 32.0));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                v.peek(),
                37.0,
                "dead-zone press drifted / snapped a finite off-grid value"
            );
            assert_eq!(
                fired.get(),
                0,
                "dead-zone press on a finite value wrote the bound Signal SPURIOUSLY"
            );
        });
    });
}

// ═══════════════════════════ RangeSlider ═══════════════════════════════

/// **totality:** any `(a, b)` tuple × domain × step paints finite thumbs +
/// between-fill (`ordered_clamped` → `fraction_of` path).
#[test]
fn prop_range_arbitrary_tuple_paints_finite() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(
                    adversarial_f32(),
                    adversarial_f32(),
                    domain(),
                    adversarial_step(),
                ),
                |(a, b, (min, max), step)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new((a, b));
                        let rs = RangeSlider::new(v.clone()).range(min, max).step(step);
                        let mut fixture = common::FixtureGeometry::default();
                        let cap = capture(&mut fixture, &rs, H_BOUNDS);
                        for r in &cap.rects {
                            prop_assert!(rect_finite(r), "range NON-FINITE rect {:?}", r);
                        }
                        for (c, radius) in &cap.circles {
                            prop_assert!(
                                c.x.is_finite() && c.y.is_finite() && radius.is_finite(),
                                "range NON-FINITE circle ({:?}, r={})",
                                c,
                                radius
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("range-slider arbitrary-tuple paint finiteness holds");
    });
}

/// **the dual-thumb invariant:** for ANY seed tuple, domain, step and
/// drag/key-step sequence, the caller signal always reads a well-formed
/// `(lo, hi)` with `lo <= hi` and BOTH halves finite. This is the
/// distinguishing RangeSlider invariant — it catches an `+Inf`-step
/// `clamp_quantize` `NaN` reaching the signal, an out-of-order write, or a
/// cross-clamp pin failing to converge.
#[test]
fn prop_range_lo_le_hi_and_finite_under_interaction() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(
                &(
                    adversarial_f32(),
                    adversarial_f32(),
                    domain(),
                    adversarial_step(),
                    prop::collection::vec((0i32..4, h_local_pointer()), 0..8),
                ),
                |(a, b, (min, max), step, ops)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let v = Signal::new((a, b));
                        let rs = RangeSlider::new(v.clone()).range(min, max).step(step);
                        let mut fixture = common::FixtureGeometry::default();
                        let _ = capture(&mut fixture, &rs, H_BOUNDS);
                        // Seed a focused thumb for the key-step arm.
                        rs.focus_thumb_for_test(true);
                        let check = |tag: &str| -> Result<(), TestCaseError> {
                            let (lo, hi) = v.peek();
                            prop_assert!(
                                lo.is_finite() && hi.is_finite(),
                                "{}: NON-FINITE tuple ({}, {}) — seed ({}, {}), step {}",
                                tag,
                                lo,
                                hi,
                                a,
                                b,
                                step
                            );
                            prop_assert!(
                                lo <= hi + 0.001,
                                "{}: INVERTED tuple lo {} > hi {} — seed ({}, {}), step {}",
                                tag,
                                lo,
                                hi,
                                a,
                                b,
                                step
                            );
                            Ok(())
                        };
                        for (kind, pos) in ops {
                            match kind {
                                0 => rs.drag_thumb_to_for_test(true, pos),
                                1 => rs.drag_thumb_to_for_test(false, pos),
                                2 => rs.key_step_for_test(1),
                                _ => rs.key_step_for_test(-1),
                            }
                            check("post-op")?;
                        }
                        Ok(())
                    })
                },
            )
            .expect("range-slider lo<=hi + finiteness invariant holds");
    });
}

// ═══════════════════════════ ProgressBar ═══════════════════════════════

/// **totality + bounds-containment:** any progress value (incl. `NaN` /
/// `±Inf` / subnormal / out-of-[0,1]) paints a finite fill that stays
/// horizontally inside the track — `clamp(progress, 0, 1) * track_width`
/// with the `is_finite` paint fallback.
#[test]
fn prop_progress_arbitrary_value_fill_finite_in_track() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(256));
        runner
            .run(&adversarial_f32(), |value| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let p = Signal::new(value);
                    let bar = ProgressBar::new(p);
                    let mut fixture = common::FixtureGeometry::default();
                    let cap = capture(&mut fixture, &bar, PROG_BOUNDS);
                    let track_lo = PROG_BOUNDS.origin.x - 0.5;
                    let track_hi = PROG_BOUNDS.origin.x + PROG_BOUNDS.size.width + 0.5;
                    for r in &cap.rects {
                        prop_assert!(rect_finite(r), "progress NON-FINITE rect {:?}", r);
                        prop_assert!(
                            r.origin.x >= track_lo && r.origin.x + r.size.width <= track_hi,
                            "progress fill {:?} escaped track [{}, {}] for value {}",
                            r,
                            track_lo,
                            track_hi,
                            value
                        );
                    }
                    prop_assert!(!cap.rects.is_empty(), "progress must paint its track");
                    Ok(())
                })
            })
            .expect("progress arbitrary-value fill finiteness + containment holds");
    });
}

/// **monotone fill:** for finite progress `lo <= hi` in `[0, 1]`, the
/// widest painted fill rect for `hi` is never narrower than `lo`'s — the
/// determinate fill grows monotonically with progress.
#[test]
fn prop_progress_fill_width_monotone() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(cfg(384));
        runner
            .run(&(0.0_f32..1.0, 0.0_f32..1.0), |(a, b)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let (lo, hi) = (a.min(b), a.max(b));
                    // The track is the full width; the determinate fill is
                    // `clamp(p)*track`. The MIN rect width is the fill (or the
                    // track when p==1); comparing the min across both is a
                    // monotone-in-p observable that never mis-identifies.
                    let fill_w = |p: f32| -> f32 {
                        let sig = Signal::new(p);
                        let bar = ProgressBar::new(sig);
                        let mut fixture = common::FixtureGeometry::default();
                        let cap = capture(&mut fixture, &bar, PROG_BOUNDS);
                        cap.rects
                            .iter()
                            .map(|r| r.size.width)
                            .fold(f32::INFINITY, f32::min)
                    };
                    let w_lo = fill_w(lo);
                    let w_hi = fill_w(hi);
                    prop_assert!(
                        w_hi >= w_lo - 0.5,
                        "fill width non-monotone: p {} → w {}, p {} → w {}",
                        lo,
                        w_lo,
                        hi,
                        w_hi
                    );
                    Ok(())
                })
            })
            .expect("progress fill-width monotonicity holds");
    });
}
