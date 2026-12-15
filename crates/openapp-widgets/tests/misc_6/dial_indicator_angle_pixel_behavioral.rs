//! **phase6.3-PickersVisualControls p63-12 (dial-rotary-control) — the LIVE
//! BEHAVIORAL / PIXEL acceptance gate for the `Dial` rotary control.**
//!
//! This is the band-aid-immune downstream-effect gate the source-presence
//! witnesses (`dial_behavior.rs` / `dial_indicator_angle_pixel.rs` /
//! `dial_public_surface.rs`) stand in for. It is authored by the EXECUTION maker
//! in the SAME atomic commit as `crates/openapp-widgets/src/dial.rs` (the symbol
//! now links, so the constructing behavioral assertions COMPILE). It drives the
//! REAL production paths over the SELF-MANAGING prod-mount path (`insert_dyn` /
//! `set_root` / `layout` / `paint`, NO `finalize()`, NO reactive node — the
//! react-gap-safe `Slider` / `RangeSlider` idiom), so a green is a green on the
//! real prod path.
//!
//! # The three observables (per the card's `## Behavioral upgrade`)
//!
//! 1. **MockPainter op-stream** — lay out a `Dial`, paint at value A, record the
//!    indicator `FillRrect` rect; `value.set(B)`, re-paint, assert the indicator
//!    `FillRrect` MOVED (the polar geometry diff). The indicator is the
//!    OUTERMOST blade at the value's angle `center + (r·cosθ, r·sinθ)`, which
//!    differs from the dim track blades by its larger size — so the moving
//!    geometry is unambiguous.
//! 2. **`dispatch_event` angular drag** — drive `MouseDown` over a known angle
//!    through the runtime, assert `value.peek()` moves proportionally to the
//!    pointer angle + the `on_change` spy fired; re-read `accessibility()` after
//!    `value.set(new)` to confirm `AxNumeric.value` tracks the bound signal.
//! 3. **Skia pixel golden** — render the `Dial` twice into a fresh raster
//!    surface (`build_test_painter` + `read_pixels`), at value A and value B
//!    whose indicators sit at DIFFERENT screen positions; sample the pixel at
//!    value A's computed indicator position (lit at A, bare track/background at
//!    B) and assert the channel DIFFERS between the two frames (the indicator
//!    MOVED), PLUS assert the indicator pixel is non-background at the EXPECTED
//!    `(cx + r·cosθ, cy + r·sinθ)` for a fixed value.
//!
//! # AP#18 revert-replay (proven by a scratch revert)
//!
//! Pinning the indicator angle to a CONSTANT (dropping the value-fed
//! `cos`/`sin`) makes both frames render the indicator at the same position →
//! the op-stream "MOVED" assert (#1) re-REDs AND the pixel channel-diff (#3)
//! re-REDs. Reverting `self.value.set(` in the drag arm → the angular-drag write
//! (#2) re-REDs (the bound signal stays at its seed + `on_change` never fires).
//! Reverting the `AxNumeric` population → the a11y-tracks assert (#2) re-REDs.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Registry: `docs/build/phase6.3-PickersVisualControls/INDEX.md` (entry dial —
//! the behavioral/pixel observable). Behavioral op-stream precedent:
//! `behav_p63_range_slider_two_thumb.rs`. Pixel-golden precedent:
//! `behav_p61_icon_widget_paint.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Renderable, Runtime, Widget, WidgetArena, WidgetId};
use openapp_widgets::{dial, Dial};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A square surface that comfortably holds the 64px-diameter dial.
const SURFACE: f32 = 96.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked `SignalScope` so its cached thread-local handle's owning
/// scope never drops — `Dial::paint` reads
/// `AccessibilityPreferences::signal().get()`, mirroring the
/// `behav_p63_range_slider_two_thumb.rs` `with_primed_prefs` helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The full-surface bounds the dial paints into.
fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE,
            height: SURFACE,
        },
    }
}

/// Mount a single `Dial` as the runtime root, laid out + painted so the widget's
/// `cached_bounds` (the angular hit-test geometry) is populated before any event
/// is dispatched. The self-managing prod-mount path (`insert_dyn` / `set_root` /
/// `layout` / `paint`) — NO `finalize()`, NO reactive node.
fn mount_painted(rt_seed: u64, d: Dial) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(d));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE,
        height: SURFACE,
    });
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

// ─────────────────────────────────────────────────────────────────────────
// OBSERVABLE 1 — MockPainter op-stream: the indicator `FillRrect` MOVES between
//   two values. The indicator is the largest fill rect (indicator_len =
//   2*TRACK_THICKNESS, larger than the track blades' TRACK_THICKNESS); its
//   center tracks `value.get()`'s angle. AP#18: a constant-angle band-aid (no
//   value-fed cos/sin) leaves the indicator stationary → re-REDs the MOVED
//   assert.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_indicator_fill_rrect_moves_between_two_values() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let mut d = dial(value.clone()).range(0.0, 1.0);

                let bounds = surface_bounds();
                // Frame A — value at min (0.0): indicator at SWEEP_START (135°).
                let _geometry_d_0 = crate::common::prepare_widget_geometry(&mut d, bounds);
                let mock_a = paint_into_mock(&d, bounds);
                let indicator_a =
                    largest_fill_rect(&mock_a).expect("frame A must record an indicator FillRrect");

                // Move the value to the far end of the sweep and re-paint.
                value.set(1.0);
                _geometry_d_0.set(Some(bounds));
                crate::common::refresh_widget_geometry(&d, bounds);
                let mock_b = paint_into_mock(&d, bounds);
                let indicator_b =
                    largest_fill_rect(&mock_b).expect("frame B must record an indicator FillRrect");

                // The indicator rect MOVED — its center differs between the two
                // values (the polar geometry diff). A constant-angle band-aid
                // would leave it at the same position.
                let center = |r: Rect| {
                    openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                        r.origin.x + r.size.width * 0.5,
                        r.origin.y + r.size.height * 0.5,
                    )
                };
                let ca = center(indicator_a);
                let cb = center(indicator_b);
                let moved = (ca.x - cb.x).hypot(ca.y - cb.y);
                assert!(
                    moved > 4.0,
                    "p63-12 OBSERVABLE 1: the indicator FillRrect must MOVE between value 0.0 and \
                     1.0 (the indicator angle is a pure function of value.get() → cos/sin polar \
                     placement). It moved only {moved:.3}px (A center {ca:?}, B center {cb:?}). \
                     AP#18: a constant-angle band-aid (no value-fed cos/sin) re-REDs this."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// OBSERVABLE 2 — `dispatch_event` angular drag: a MouseDown at a known angle
//   writes the bound signal proportionally + fires on_change; the published
//   AxNumeric.value tracks the bound signal after an external set.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_angular_drag_writes_signal_and_a11y_tracks() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let (received, _watch) = common::watch_changes(&value);
                let d = dial(value.clone())
                    .range(0.0, 1.0);

                let mut runtime = mount_painted(8120, d);

                // Press at the TOP of the dial (center.x, well above center): in
                // screen coords (Y down) that is angle -90° = 270°. Over the
                // gap-bottom sweep [135° .. 405°], 270° is the mid-sweep point →
                // fraction ≈ 0.5 → value ≈ 0.5.
                let center = SURFACE * 0.5;
                let press = openapp_geo::space::Point::new (
                     center,
                     center - 24.0, // above center → top of the dial
                );
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }.build());
                openapp_signals::SignalRuntime::flush();

                let v = value.peek();
                assert!(
                    (v - 0.5).abs() < 0.08,
                    "p63-12 OBSERVABLE 2: a MouseDown at the TOP of the dial (mid-sweep, 270°) must \
                     write ~0.5 to the bound Signal<f32> via the angular mapping. value.peek() = {v}. \
                     AP#18: reverting self.value.set( leaves it at the 0.0 seed."
                );
                openapp_signals::SignalRuntime::flush();
                let observed = received.borrow().clone();
                assert!(
                    !observed.is_empty(),
                    "p63-12 OBSERVABLE 2: on_change must fire on the angular-drag write-back. \
                     AP#18: reverting self.value.set( / the write path leaves on_change unfired."
                );
                // The on_change spy carried the same ~0.5 value the signal holds.
                let last = *observed.last().unwrap();
                assert!(
                    (last - v).abs() < 1e-3,
                    "p63-12 OBSERVABLE 2: the last on_change value ({last}) equals the bound \
                     signal's new value ({v})."
                );

                // Keep the runtime alive to the end of the body (the dial root
                // owns the bound signal subscription).
                drop(runtime);
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// OBSERVABLE 2b — a11y publish tracks the bound signal (direct widget read, no
//   arena downcast needed): construct a Dial, set the signal, read
//   accessibility() and confirm AxRole::Slider + AxNumeric.value reflects the
//   current value (and re-reflects after a second set).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_accessibility_numeric_tracks_bound_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.25);
                let d = dial(value.clone()).range(0.0, 1.0).step(0.05);

                let node = d.accessibility().expect("Dial publishes an a11y node");
                assert_eq!(
                    node.role,
                    openapp_a11y::AxRole::Slider,
                    "p63-12 OBSERVABLE 2b: Dial publishes the EXISTING AxRole::Slider (no new variant)."
                );
                let numeric = node
                    .state
                    .numeric
                    .expect("p63-12 OBSERVABLE 2b: AxState.numeric must be populated (the navigable carrier)");
                // f32 → f64 widening is lossy (e.g. 0.05f32 as f64 =
                // 0.05000000074505806), so compare within a tolerance.
                let approx = |a: Option<f64>, want: f64, what: &str| {
                    let got = a.unwrap_or_else(|| panic!("p63-12 OBSERVABLE 2b: {what} must be Some"));
                    assert!(
                        (got - want).abs() < 1e-4,
                        "p63-12 OBSERVABLE 2b: {what} must reflect {want} (got {got}). AP#18: \
                         removing the AxNumeric population re-REDs this."
                    );
                };
                approx(numeric.value, 0.25, "AxNumeric.value (== value.peek())");
                approx(numeric.min, 0.0, "AxNumeric.min");
                approx(numeric.max, 1.0, "AxNumeric.max");
                approx(numeric.step, 0.05, "AxNumeric.step (the quantization step)");

                // After an external set the re-read tracks the new value.
                value.set(0.8);
                let node2 = d.accessibility().expect("Dial publishes an a11y node");
                approx(
                    node2.state.numeric.and_then(|n| n.value),
                    0.8,
                    "AxNumeric.value after value.set(0.8) (tracks the bound signal)",
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// OBSERVABLE 3 — Skia pixel golden: render the Dial at two values into a raster
//   surface; the pixel at value A's computed indicator position is lit at A but
//   bare at B (the indicator MOVED), AND the indicator pixel is non-background
//   at the EXPECTED `(cx + r·cosθ, cy + r·sinθ)` for a fixed value. AP#18: a
//   constant-angle band-aid leaves both frames identical at A's position →
//   re-REDs the channel-diff.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_indicator_pixel_lit_at_value_angle_and_moves() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = surface_bounds();

                // Construct a Dial bound to value A (min = 0.0, indicator at the
                // lower-left sweep start), paint once to populate cached_bounds,
                // and ask the production geometry for A's indicator center.
                let value = Signal::<f32>::new(0.0);
                let mut d = dial(value.clone()).range(0.0, 1.0);
                let _geometry_d_1 = crate::common::prepare_widget_geometry(&mut d, bounds);
                let _ = paint_into_mock(&d, bounds); // populate cached_bounds
                let center_a = d.indicator_center_for_test(0.0);
                // Share the exact bound source used by the Dial; lift once into
                // this detached raster canvas's canonical allocation.
                let owner = openapp_widget::GeometryBounds::default();
                owner.bind(_geometry_d_1.read_only());
                let center_a = owner.to_committed(center_a);

                // Render frame A (value 0.0) and frame B (value 1.0) into fresh
                // raster surfaces over a WHITE background; the cascaded accent is
                // `NEUTRAL_TEXT_BLACK`, so the lit indicator reads as a
                // dark-on-white pixel (`is_lit` = appreciably below white).
                let mut surf_a = render_dial(&d, bounds);
                value.set(1.0);
                let mut surf_b = render_dial(&d, bounds);

                let px_a = sample(&mut surf_a, center_a);
                let px_b = sample(&mut surf_b, center_a);

                // (i) The indicator pixel is non-background (lit) at A's computed
                //     angle position in frame A.
                assert!(
                    is_lit(px_a),
                    "p63-12 OBSERVABLE 3: the indicator pixel at value A's computed angle position \
                     {center_a:?} must be NON-background (lit) in frame A — the indicator paints at \
                     (cx + r·cosθ, cy + r·sinθ) for value.get(). Sampled RGBA {px_a:?}."
                );

                // (ii) The SAME screen position is bare (background) in frame B
                //      (the indicator MOVED to value B's angle). AP#18: a
                //      constant-angle band-aid leaves it lit in both frames.
                let channel_diff = (px_a.0 as i32 - px_b.0 as i32).abs()
                    + (px_a.1 as i32 - px_b.1 as i32).abs()
                    + (px_a.2 as i32 - px_b.2 as i32).abs()
                    + (px_a.3 as i32 - px_b.3 as i32).abs();
                assert!(
                    channel_diff > 32,
                    "p63-12 OBSERVABLE 3: the pixel at value A's indicator position {center_a:?} must \
                     DIFFER between frame A (value 0.0, lit) and frame B (value 1.0, bare) — the \
                     indicator MOVED with the value. channel_diff = {channel_diff} (A {px_a:?}, B \
                     {px_b:?}). AP#18: pinning θ to a constant re-REDs this."
                );
            });
        });
    });
}

// ── helpers ────────────────────────────────────────────────────────────────

/// The largest recorded fill rect (by area) in the op-stream — the dial's
/// indicator (`indicator_len = 2*TRACK_THICKNESS`, larger than the dim
/// `TRACK_THICKNESS` track blades).
fn largest_fill_rect(mock: &MockPainter) -> Option<Rect> {
    mock.rect_fill_calls().map(|(r, _)| r).max_by(|a, b| {
        (a.size.width * a.size.height)
            .partial_cmp(&(b.size.width * b.size.height))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Render `widget` through its REAL production `Renderable::paint` into a fresh
/// white-cleared raster surface so the cascaded `NEUTRAL_TEXT_BLACK` accent pixel
/// reads as "lit" (dark-on-white). Mirrors `behav_p61_icon_widget_paint.rs`'s
/// render harness.
fn render_dial(widget: &Dial, bounds: Rect) -> skia_safe::Surface {
    let extent = SURFACE.ceil() as i32;
    let info = skia_safe::ImageInfo::new_n32_premul((extent, extent), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    // Fill the background white explicitly through the painter so the surface is
    // a known background before the widget paints (mirrors the icon harness'
    // origin no-op touch).
    painter.fill_rect(bounds, &Paint::Solid(Color::rgba(255, 255, 255, 255)));

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        widget.paint(&mut ctx, bounds);
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Canonical RGBA8888/Unpremul ImageInfo (arch-independent readback).
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Sample a single pixel back as canonical RGBA `(R, G, B, A)`, clamping to the
/// surface bounds.
fn sample(
    surface: &mut skia_safe::Surface,
    p: openapp_geo::space::Point<openapp_geo::space::Committed>,
) -> (u8, u8, u8, u8) {
    let x = (p.x.round() as i32).clamp(0, SURFACE as i32 - 1);
    let y = (p.y.round() as i32).clamp(0, SURFACE as i32 - 1);
    let info = canonical_rgba_info(1, 1);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

/// A pixel is "lit" (the dark indicator/accent, not the white background) iff
/// its RGB sum is appreciably below pure white (3×255 = 765).
fn is_lit(px: (u8, u8, u8, u8)) -> bool {
    (px.0 as u32 + px.1 as u32 + px.2 as u32) < 765 - 48
}
