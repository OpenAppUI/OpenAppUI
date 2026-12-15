//! **Adversarial-conformance card M — C4 (environment-churn-DURING-interaction):
//! scale-factor change MID-DRAG on the four pointer-drag value controls
//! (`Slider`, `Dial`, `RangeSlider`, `ColorPicker`).**
//!
//! ## The adversarial axis
//!
//! The brief's headline C4×mid-interaction gap: begin a drag at device scale
//! `1.0`, swap the window scale factor to `2.0` MID-gesture (re-painting the
//! live tree under the new scale), then continue the drag along the SAME
//! logical pointer path — and assert the thumb keeps tracking the pointer with
//! **no discontinuity** (no jump, no frozen value, no sub-pixel drift).
//!
//! ## The oracle (documented behavior, NOT no-crash)
//!
//! ARCH's scale model (`spec_red_runtime_scale_factor.rs`, ARCH §3.1:126 /
//! §7.2 step 4) is **logical-pixels-everywhere + scale-applied-ONCE-at-paint**
//! with a **per-frame PULL**: the device scale is read on demand from the
//! window each frame and applied only as a `canvas.scale` before the widget
//! paint pass. Widget *geometry* (layout bounds, cached hit rects) and pointer
//! *events* (`UiEvent::Mouse*.pos`) are BOTH in logical pixels — `dispatch_event`
//! never rescales the incoming `pos`. Every one of these four controls maps its
//! drag by comparing the logical pointer against geometry it cached at paint
//! (`Slider::cached_bounds` / `drag_to`, `Dial::cached_bounds` /
//! `angular_value_at`, `RangeSlider::cached_bounds` / `horizontal_track`,
//! `ColorPicker::sv_rect`|`hue_rect`), none of which reads the device scale.
//!
//! Therefore the DOCUMENTED post-condition is **scale-invariance of drag
//! tracking**: the value a drag produces from a fixed logical pointer path must
//! be *identical* whether or not the scale is swapped (and re-painted) mid-drag.
//! A widget that accidentally multiplied its cached geometry by the PaintCtx
//! scale — or snapped it to a scale-dependent pixel grid — would shift the
//! mapping and make the thumb *jump* at the swap; that is the divergence these
//! witnesses would catch.
//!
//! ## Method — perfect-isolation dual run (band-aid-immune value channel)
//!
//! Each cell drives the drag TWICE through the real production pipeline
//! (`Runtime` + `dispatch_event` + `paint`) over an *identical* event+paint
//! sequence, changing ONLY the scale the mid-drag re-paint runs at:
//!
//!   * baseline  — the mid-drag re-paint runs at scale `1.0`;
//!   * adversary — the mid-drag re-paint runs at scale `2.0`.
//!
//! The observable is the bound `Signal` value snapshot after each move (the
//! same channel the AP#18 drag witnesses assert), read via `.peek()`. The two
//! trajectories must be **exactly equal** (the scale is the only difference, and
//! it must not reach the value math), AND the trajectory must be non-trivial
//! (the drag genuinely tracked the pointer, so equality is not vacuous). The
//! per-frame scale PULL is proven live by asserting `Runtime::scale_factor()`
//! reflects the swapped value at the moment of the mid-drag re-paint.
//!
//! ## Harness-feasibility spike (card M sub-deliverable)
//!
//! A LIVE `HeadlessHarness` scale swap mid-gesture is NOT cleanly reachable: its
//! scale + physical surface are fixed at construction (`with_scale_factor`,
//! headless.rs:358) with no mid-flight rescale+reallocate seam, and
//! `with_scale_factor` is flagged flaky under nextest. The per-frame PULL,
//! however, IS drivable headless through the public
//! `Runtime::set_scale_factor_provider` seam backed by a shared `Cell<f32>` —
//! so these witnesses drive the per-frame path directly and read the value
//! channel through `MockPainter` paints. RESIDUAL: a fully-live windowed
//! scale-swap (monitor drag across DPI boundaries) is v0.2 territory
//! (`UiEvent::ScaleFactorChanged` is deliberately absent in v0.1) and is not
//! exercised here.
//!
//! Framedumps (real Skia raster, single-process, deterministic — NOT the flaky
//! `HeadlessHarness` scale path) are written to the campaign scratchpad as
//! visual evidence: each control rendered at scale 1× and 2× with the thumb at
//! the same logical drag fraction shows the identical logical placement at both
//! resolutions.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --test behav_adv_c4_scale_mid_drag_slider_family
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::fs;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget, WidgetArena};
use openapp_widgets::{color_picker, dial, range_slider, Slider};

#[allow(unused_imports)]
use crate::common;
use common::{contrast_probe, new_skia_surface, on_main, MockPainter};

// ─────────────────────────────────────────────────────────────────────────
// Shared drivers
// ─────────────────────────────────────────────────────────────────────────

fn framedump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/M")
}

/// Mount a widget as the runtime root with a swappable per-frame scale provider
/// backed by `scale` (a shared `Cell<f32>`). Lays out + paints once so the
/// widget's cached hit geometry is populated before any event. Mirrors
/// `color_picker_drag_behavior.rs`'s prod-mount path plus the
/// `set_scale_factor_provider` PULL seam.
fn mount(seed: u64, w: Box<dyn Widget>, size: Size, scale: Rc<Cell<f32>>) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let sc = scale.clone();
    rt.bind_window_sink(std::rc::Rc::new(
        openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(move || {
            sc.get()
        })),
    ));
    let (id, _h) = rt.insert_dyn_scoped(w);
    rt.set_root(id);
    rt.layout(size);
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);
    rt
}

/// Render `w` into a fresh real Skia raster surface at `scale` (physical =
/// logical × scale), then write it as a PNG framedump. Single-process,
/// deterministic — deliberately NOT the flaky `HeadlessHarness` scale path.
fn dump(w: &dyn Widget, logical: Size, scale: f32, name: &str) {
    let pw = (logical.width * scale).round().max(1.0) as u32;
    let ph = (logical.height * scale).round().max(1.0) as u32;
    let surface = new_skia_surface(pw, ph);
    let mut painter = build_test_painter(surface);
    // The canvas magnification the runtime applies once at paint (§7.2 step 4).
    painter.scale(scale, scale);
    let full = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: logical,
    };
    painter.fill_rect(full, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    let theme = std::rc::Rc::new(openapp_style::Theme::light());
    let mut geometry = common::FixtureGeometry::default();
    geometry.publish_with_theme(
        w,
        full,
        openapp_style::ComputedStyle::from_theme(&theme),
        theme.clone(),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(w),
    );
    // These are fresh snapshot widgets, not the mounted interaction owners.
    openapp_signals::SignalRuntime::settle_derived();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let style = openapp_style::ComputedStyle::from_theme(&theme);
        let geometry_ctx = openapp_widget::GeometryCtx::new_detached(
            &style,
            &theme,
            &arena,
            id,
            openapp_geo::space::Rect::new(0.0, 0.0, logical.width, logical.height),
            scale,
            openapp_geo::LayoutDirection::Ltr,
        );
        geometry_ctx.prepare_detached(w, full);
        openapp_signals::SignalRuntime::settle_derived();
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            scale,
            id,
            &arena,
        );
        geometry.paint_body(&mut ctx, w);
    }
    let mut surface = drain_test_painter(painter).expect("test painter must return its surface");
    let png = contrast_probe::surface_to_png_bytes(&mut surface);
    let dir = framedump_dir();
    fs::create_dir_all(&dir).ok();
    fs::write(dir.join(name), png).expect("write framedump png");
}

const EPS: f32 = 1e-6;

/// Bit-for-bit float-vector equality helper with a legible diff on failure.
fn assert_traj_eq(baseline: &[f32], adversary: &[f32], widget: &str) {
    assert_eq!(
        baseline.len(),
        adversary.len(),
        "card-M {widget}: trajectory lengths differ",
    );
    for (i, (b, a)) in baseline.iter().zip(adversary.iter()).enumerate() {
        assert!(
            (b - a).abs() <= EPS,
            "card-M {widget} C4 CONTRACT (scale-invariant drag tracking): the value \
             produced from the SAME logical pointer path must be IDENTICAL whether the \
             mid-drag re-paint runs at scale 1.0 (baseline) or 2.0 (adversary) — the \
             device scale is applied ONCE at paint and MUST NOT reach the drag→value \
             math (ARCH §3.1:126/§7.2 step 4, logical-pixels-everywhere). Diverged at \
             step {i}: baseline={b}, adversary={a}. A non-zero delta means the scale \
             swap perturbed the mapping (cached geometry scaled/snapped by the PaintCtx \
             scale), i.e. the thumb JUMPED at the swap.",
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 1 — Slider (horizontal linear drag)
// ─────────────────────────────────────────────────────────────────────────

const SLIDER_SIZE: Size = Size {
    width: 300.0,
    height: 48.0,
};

/// Drive a horizontal slider drag left→right; the mid-drag re-paint runs at
/// `mid_scale`. Returns the value snapshot after each move.
fn run_slider(seed: u64, mid_scale: f32) -> Vec<f32> {
    let sig = Signal::new(0.0_f32);
    let s = Slider::new(sig.clone()).range(0.0, 100.0);
    let scale = Rc::new(Cell::new(1.0_f32));
    let mut rt = mount(seed, Box::new(s), SLIDER_SIZE, scale.clone());

    let y = SLIDER_SIZE.height * 0.5;
    let mut traj = Vec::new();
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(75.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(150.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());

    // ── mid-drag environment churn: swap the per-frame scale + re-paint ──
    scale.set(mid_scale);
    assert!(
        (rt.scale_factor() - mid_scale).abs() <= EPS,
        "card-M Slider spike: the per-frame scale PULL must reflect the swapped \
         provider value (Runtime::scale_factor() == {mid_scale}); got {}",
        rt.scale_factor(),
    );
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);

    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(225.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(270.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(270.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj
}

#[test]
fn slider_scale_swap_mid_drag_keeps_tracking_pointer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let baseline = run_slider(0x4D01_0001, 1.0);
            let adversary = run_slider(0x4D01_0002, 2.0);

            // Sanity: the drag genuinely tracked the pointer rightward (so the
            // equality below is a real invariant, not a frozen-value vacuity).
            assert!(
                baseline[0] < baseline[1] && baseline[1] < baseline[2] && baseline[2] < baseline[3],
                "card-M Slider: drag must monotonically track the pointer rightward; \
                 got {baseline:?}",
            );
            assert!(
                baseline[3] > 60.0,
                "card-M Slider: the final drag (~90% of 0..100) must exceed 60; got {}",
                baseline[3],
            );

            assert_traj_eq(&baseline, &adversary, "Slider");

            // Framedumps: the thumb at the same logical fraction at 1× and 2×.
            let mk = |v: f32| Slider::new(Signal::new(v)).range(0.0, 100.0);
            dump(&mk(baseline[1]), SLIDER_SIZE, 1.0, "slider_mid_scale1x.png");
            dump(&mk(baseline[1]), SLIDER_SIZE, 2.0, "slider_mid_scale2x.png");
            dump(
                &mk(baseline[3]),
                SLIDER_SIZE,
                2.0,
                "slider_final_scale2x.png",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 2 — Dial (angular rotary drag)
// ─────────────────────────────────────────────────────────────────────────

const DIAL_SIZE: Size = Size {
    width: 160.0,
    height: 160.0,
};

fn run_dial(seed: u64, mid_scale: f32) -> Vec<f32> {
    let sig = Signal::new(50.0_f32);
    let d = dial(sig.clone()).range(0.0, 100.0);
    let scale = Rc::new(Cell::new(1.0_f32));
    let mut rt = mount(seed, Box::new(d), DIAL_SIZE, scale.clone());

    // Off-center points at distinct angles around the ring (center = 80,80,
    // radius ≈ 60). Distinct angles ⇒ distinct angular values.
    let pts = [
        openapp_geo::space::Point::new(80.0, 140.0), // straight down
        openapp_geo::space::Point::new(138.0, 80.0), // right
        openapp_geo::space::Point::new(80.0, 22.0),  // up
        openapp_geo::space::Point::new(26.0, 80.0),  // left
    ];
    let mut traj = Vec::new();
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[0];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[1];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());

    scale.set(mid_scale);
    assert!((rt.scale_factor() - mid_scale).abs() <= EPS);
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);

    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[2];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[3];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[3];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj
}

#[test]
fn dial_scale_swap_mid_drag_keeps_tracking_pointer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let baseline = run_dial(0x4D02_0001, 1.0);
            let adversary = run_dial(0x4D02_0002, 2.0);

            // Sanity: the angular drag genuinely moved the value (the four ring
            // points map to distinct angles, so the trajectory must not be flat).
            let all_equal = baseline.iter().all(|v| (v - baseline[0]).abs() <= EPS);
            assert!(
                !all_equal,
                "card-M Dial: the angular drag over four distinct ring angles must \
                 change the value (non-vacuous); got {baseline:?}",
            );

            assert_traj_eq(&baseline, &adversary, "Dial");

            let mk = |v: f32| dial(Signal::new(v)).range(0.0, 100.0);
            dump(&mk(baseline[1]), DIAL_SIZE, 1.0, "dial_mid_scale1x.png");
            dump(&mk(baseline[1]), DIAL_SIZE, 2.0, "dial_mid_scale2x.png");
            dump(&mk(baseline[3]), DIAL_SIZE, 2.0, "dial_final_scale2x.png");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 3 — RangeSlider (dual-thumb linear drag)
// ─────────────────────────────────────────────────────────────────────────

const RANGE_SIZE: Size = Size {
    width: 300.0,
    height: 48.0,
};

/// Drive the UPPER thumb of a range slider right→left; the mid-drag re-paint
/// runs at `mid_scale`. Returns the `(lo, hi)` tuple after each move, flattened
/// interleaved for a single comparable trajectory.
fn run_range(seed: u64, mid_scale: f32) -> Vec<(f32, f32)> {
    let sig = Signal::new((20.0_f32, 80.0_f32));
    let rs = range_slider(sig.clone()).range(0.0, 100.0);
    let scale = Rc::new(Cell::new(1.0_f32));
    let mut rt = mount(seed, Box::new(rs), RANGE_SIZE, scale.clone());

    let y = RANGE_SIZE.height * 0.5;
    let mut traj = Vec::new();
    // Press near the upper thumb (right side) → grabs the upper thumb.
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(270.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(240.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());

    scale.set(mid_scale);
    assert!((rt.scale_factor() - mid_scale).abs() <= EPS);
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);

    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(210.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(180.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = openapp_geo::space::Point::new(180.0, y);
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj
}

#[test]
fn range_slider_scale_swap_mid_drag_keeps_tracking_pointer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let baseline = run_range(0x4D03_0001, 1.0);
            let adversary = run_range(0x4D03_0002, 2.0);

            // Sanity: the upper thumb tracked leftward (hi decreased); the lower
            // thumb (lo == 20) stayed put.
            assert!(
                baseline[0].1 > baseline[3].1,
                "card-M RangeSlider: the upper thumb must track the pointer leftward \
                 (hi decreases); got {baseline:?}",
            );
            assert!(
                baseline.iter().all(|(lo, _)| (lo - 20.0).abs() <= 0.5),
                "card-M RangeSlider: the un-dragged lower thumb must stay at ~20; got \
                 {baseline:?}",
            );

            assert_eq!(baseline.len(), adversary.len());
            for (i, (b, a)) in baseline.iter().zip(adversary.iter()).enumerate() {
                assert!(
                    (b.0 - a.0).abs() <= EPS && (b.1 - a.1).abs() <= EPS,
                    "card-M RangeSlider C4 CONTRACT (scale-invariant drag tracking): the \
                     (lo,hi) produced from the SAME logical pointer path must be identical \
                     whether the mid-drag re-paint runs at 1.0 (baseline) or 2.0 \
                     (adversary). Diverged at step {i}: baseline={b:?}, adversary={a:?}.",
                );
            }

            let mk = |lo: f32, hi: f32| range_slider(Signal::new((lo, hi))).range(0.0, 100.0);
            let (l1, h1) = baseline[1];
            let (l3, h3) = baseline[3];
            dump(&mk(l1, h1), RANGE_SIZE, 1.0, "range_mid_scale1x.png");
            dump(&mk(l1, h1), RANGE_SIZE, 2.0, "range_mid_scale2x.png");
            dump(&mk(l3, h3), RANGE_SIZE, 2.0, "range_final_scale2x.png");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 4 — ColorPicker (2-D saturation/value field drag)
// ─────────────────────────────────────────────────────────────────────────

const CP_SIZE: Size = Size {
    width: 200.0,
    height: 240.0,
};

/// Drive an SV-field drag across the color picker; the mid-drag re-paint runs
/// at `mid_scale`. Returns the bound `Color` after each move.
fn run_color(seed: u64, mid_scale: f32) -> Vec<Color> {
    let sig = Signal::new(Color::from_hsv(0.0, 0.3, 0.3, 1.0));
    let cp = color_picker(sig.clone());
    let scale = Rc::new(Cell::new(1.0_f32));
    let mut rt = mount(seed, Box::new(cp), CP_SIZE, scale.clone());

    // Points inside the SV field (the leading square, top-left region).
    let pts = [
        openapp_geo::space::Point::new(190.0, 8.0), // top-right → s≈1, v≈1
        openapp_geo::space::Point::new(150.0, 30.0), // moving in/down
        openapp_geo::space::Point::new(90.0, 60.0),
        openapp_geo::space::Point::new(40.0, 90.0),
    ];
    let mut traj = Vec::new();
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[0];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[1];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());

    scale.set(mid_scale);
    assert!((rt.scale_factor() - mid_scale).abs() <= EPS);
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);

    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[2];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[3];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj.push(sig.peek());
    let _ = rt.dispatch_event(&{
        let __w606_input_0 = pts[3];
        let p: Point = __w606_input_0;
        openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build()
    });
    traj
}

#[test]
fn color_picker_scale_swap_mid_drag_keeps_tracking_pointer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let baseline = run_color(0x4D04_0001, 1.0);
            let adversary = run_color(0x4D04_0002, 2.0);

            // Sanity: the SV drag genuinely moved the bound color (non-vacuous).
            let moved = baseline.iter().any(|c| *c != baseline[0]);
            assert!(
                moved,
                "card-M ColorPicker: the SV-field drag must change the bound color \
                 (non-vacuous)",
            );

            assert_eq!(baseline.len(), adversary.len());
            for (i, (b, a)) in baseline.iter().zip(adversary.iter()).enumerate() {
                assert_eq!(
                    b, a,
                    "card-M ColorPicker C4 CONTRACT (scale-invariant drag tracking): the \
                     bound Color produced from the SAME logical SV-field pointer path must \
                     be identical whether the mid-drag re-paint runs at 1.0 (baseline) or \
                     2.0 (adversary). Diverged at step {i}.",
                );
            }

            let mk = |c: Color| color_picker(Signal::new(c));
            dump(&mk(baseline[1]), CP_SIZE, 1.0, "color_mid_scale1x.png");
            dump(&mk(baseline[1]), CP_SIZE, 2.0, "color_mid_scale2x.png");
            dump(&mk(baseline[3]), CP_SIZE, 2.0, "color_final_scale2x.png");
        });
    });
}
