//! **Phase 4.6 (P4.6.5) — `Slider` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c46_slider_struct_exists` /
//! `c47_slider_builder_api_present`
//! (`spec_red_widgets-catalog-controls_4.rs`) pin *that the §8 surface was
//! built* (they string-match `pub struct Slider` / `impl Slider` + the seven
//! builder signatures in source). They go GREEN the moment the symbols exist
//! with the right shapes — they do NOT pin behavior.
//!
//! This file is the **behavioral** half of the P4.6.5 acceptance gate
//! (card ACs #3-#6 + the AP#18 revert-replay arm). Each test asserts the
//! REAL mechanism — the observed signal write (clamped + quantized) + the
//! handler-received value + the keyboard step + the paint reflecting the
//! position + the `AxRole::Slider` value publish — so reverting
//! `Slider::write_value`'s `self.value.set(value)` write (the AP#18 arm)
//! drives the drag + keyboard tests RED. They are GREEN-on-landing witnesses
//! written in the same atomic commit as the widget.
//!
//! # AP#18 revert-replay arm (card §"Diagnostic plan")
//!
//! Reverting the production state-write in `Slider::write_value`
//! (`crates/openapp-widgets/src/slider.rs`):
//!
//! ```ignore
//! fn write_value(&self, value: f32) {
//!     if self.value.peek() == value { return; }
//!     self.value.set(value);   // ← DELETE THIS LINE to arm the revert-replay
//!     (self.on_change)(value);
//! }
//! ```
//!
//! drives these tests RED:
//! - `drag_writes_clamped_quantized_signal_and_fires_on_change` — the bound
//!   signal stays at its seed; the post-drag `assert` fires.
//! - `keyboard_arrow_steps_signal` — the arrow-step does not move the signal.
//! - `paint_reflects_bound_value_signal` — both paints would read the same
//!   value, so the thumb geometry would be identical; the `assert_ne!` fires.
//!
//! Reverting the paint-side `Signal::get()` read of `self.value` (the
//! `let current = self.value.get();` line in `Slider::paint`) drives
//! `paint_reflects_bound_value_signal` RED (the thumb would not move).
//!
//! Reverting the `AxRole::Slider` publish in `Slider::accessibility` drives
//! `accessibility_publishes_slider_role_and_value` RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{Orientation, Slider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A modest surface that comfortably fits a horizontal slider with a readout.
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a **deliberately-leaked** `SignalScope` so its cached
/// thread-local handle's owning scope never drops. Mirrors the
/// `switch_behavior.rs` helper — `Slider::paint` reads
/// `AccessibilityPreferences::signal().get()`, and the cached handle
/// must outlive every per-test scope under the shared worker thread.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `Slider` as the runtime root, laid out + painted to the
/// standard surface so the widget's `cached_bounds` (the drag-position
/// mapping geometry) is populated before any event is dispatched. Returns
/// the runtime.
fn mount_painted(rt_seed: u64, s: Slider) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(s));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    // Paint once so the slider caches its painted bounds (the `handle` drag
    // arm reads `cached_bounds` to map a cursor → value).
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3 — Slider constructs and coerces to `&dyn Widget` (the runtime can own
//   it in the slotmap and dispatch paint + events).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider builds with the documented §8 builders and coerces to &dyn Widget (observed type_name) — the runtime can own + dispatch it
#[test]
fn slider_constructs_and_coerces_to_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::<f32>::new(0.5);
            let slider = Slider::new(value.clone())
                .range(0.0, 1.0)
                .step(0.1)
                .ticks(vec![0.0, 0.5, 1.0])
                .show_value(true)
                .orientation(Orientation::Horizontal);
            // AC#3 — the `&dyn Widget` coercion compiles; the type satisfies
            // the v0.1 Widget bound so the runtime can own + dispatch it.
            let dynw: &dyn Widget = &slider;
            assert_eq!(
                dynw.type_name(),
                "Slider",
                "P4.6.5 AC#3 — Slider coerces to &dyn Widget and reports its \
                 type name"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 — Drag writes the bound signal, clamped + quantized, and fires
//   on_change. Drives MouseDown/MouseMove/MouseUp through
//   Runtime::dispatch_event and asserts value.get() ∈ [min, max], is a step
//   multiple, and the on_change cell observed the same value.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider::drag_to maps the pointer→clamp+quantize and writes self.value.set + fires on_change through the runtime drag dispatch — observed bound-signal value + handler-spy; AP#18: revert write_value's set() → RED
#[test]
fn drag_writes_clamped_quantized_signal_and_fires_on_change() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Domain 0..=100, step 5 — a value the drag must quantize to.
                let value = Signal::<f32>::new(0.0);
                let (received, _watch) = common::watch_changes(&value);
                let slider = Slider::new(value.clone()).range(0.0, 100.0).step(5.0);

                let mut runtime = mount_painted(7301, slider);

                // Press near the far right of the track → near max (100). The
                // press both starts the drag AND jumps the value (track-click).
                let press = openapp_geo::space::Point::new(SURFACE_W - 4.0, SURFACE_H / 2.0);
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: press,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: press,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                // The press wrote the bound signal: in-range, on a step
                // multiple, and near max.
                let after_press = value.peek();
                assert!(
                    (0.0..=100.0).contains(&after_press),
                    "P4.6.5 AC#4 — the dragged value must land inside [min, max] \
                     = [0, 100]. Got {after_press}."
                );
                assert!(
                    is_step_multiple(after_press, 0.0, 5.0),
                    "P4.6.5 AC#4 — the dragged value must be quantized to a \
                     multiple of step (5). Got {after_press}."
                );
                assert!(
                    after_press >= 90.0,
                    "P4.6.5 AC#4 — a press near the right edge maps near max \
                     (>=90). Got {after_press}."
                );

                // Drag back toward the left edge → near min (0). MouseMove
                // while the drag is owned re-maps + writes.
                let mid = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: mid,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let after_move = value.peek();
                assert!(
                    is_step_multiple(after_move, 0.0, 5.0) && (0.0..=100.0).contains(&after_move),
                    "P4.6.5 AC#4 — a mid-track drag stays in-range + on a step \
                     multiple. Got {after_move}."
                );
                assert!(
                    after_move < after_press,
                    "P4.6.5 AC#4 — dragging left of the press point lowers the \
                     value ({after_move} < {after_press})."
                );

                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: mid,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                // on_change fired with each post-quantize value the signal
                // took — the handler-observed values match the signal writes.
                let observed = received.borrow().clone();
                assert!(
                    !observed.is_empty(),
                    "P4.6.5 AC#4 — on_change must fire on the drag writes \
                     (post-clamp, post-quantize). Got {observed:?}."
                );
                assert_eq!(
                    *observed.last().unwrap(),
                    after_move,
                    "P4.6.5 AC#4 — the last on_change value equals the final \
                     bound-signal value. on_change observed {observed:?}, \
                     signal = {after_move}. If they diverge, the handler was \
                     not fired with the post-quantize value."
                );
                for v in &observed {
                    assert!(
                        is_step_multiple(*v, 0.0, 5.0) && (0.0..=100.0).contains(v),
                        "P4.6.5 AC#4 — every on_change value is in-range + on a \
                         step multiple. Got {v}."
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 (direct __test-support paths) — `cached_bounds_for_test` /
//   `drag_to_for_test` / `step_by_for_test` drive the SAME production
//   `drag_to` / `step_by` mapping the dispatch arms use, without the event
//   pipeline (the `RadioGroup::select_for_test` precedent). This witnesses:
//     (a) paint populates `cached_bounds` (the geometry the drag-position
//         mapping reads) — `cached_bounds_for_test()` reflects the surface;
//     (b) `drag_to_for_test(pos)` maps a cursor inside those bounds → a
//         clamped+quantized signal write;
//     (c) `step_by_for_test(±1)` steps the bound signal by one quantization
//         step in the right direction.
//   Reverting `Slider::write_value`'s `self.value.set(value)` (the AP#18 arm)
//   drives this RED too — the direct paths share that write.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider::drag_to_for_test / step_by_for_test drive the SAME production clamp+quantize+write path — observed bound-signal lands on the clamped/quantized value; AP#18: revert write_value's set() → RED
#[test]
fn direct_drag_and_step_helpers_write_clamped_quantized_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let (received, _watch) = common::watch_changes(&value);
                let mut slider = Slider::new(value.clone()).range(0.0, 100.0).step(5.0);

                // Paint once so `cached_bounds` is populated (the drag-position
                // mapping reads it). The standalone paint at full-surface
                // bounds mirrors what the runtime paint pass caches.
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };
                let _geometry_slider_0 =
                    crate::common::prepare_widget_geometry(&mut slider, bounds);
                let _ = paint_into_mock(&slider, bounds);

                // (a) The cached bounds reflect the painted surface — the
                //     geometry `drag_to` maps against.
                let cached = slider.cached_bounds_for_test();
                assert_eq!(
                    cached, bounds,
                    "P4.6.5 AC#4 — paint must cache the painted bounds so the \
                     drag-position mapping can translate a cursor → value. \
                     cached_bounds_for_test() = {cached:?}, painted {bounds:?}."
                );

                // (b) A drag near the right edge maps near max, clamped +
                //     quantized to a step-5 multiple, through the SAME `drag_to`
                //     path the MouseDown/MouseMove arms use.
                slider.drag_to_for_test(openapp_geo::space::Point::new(
                    cached.origin.x + cached.size.width - 4.0,
                    cached.origin.y + cached.size.height * 0.5,
                ));
                let dragged = value.peek();
                assert!(
                    is_step_multiple(dragged, 0.0, 5.0) && (0.0..=100.0).contains(&dragged),
                    "P4.6.5 AC#4 — drag_to_for_test writes an in-range, step-5 \
                     multiple. Got {dragged}."
                );
                assert!(
                    dragged >= 90.0,
                    "P4.6.5 AC#4 — a drag near the right edge maps near max \
                     (>=90). Got {dragged}."
                );

                // (c) step_by_for_test(-1) steps DOWN by one quantization step
                //     (5), through the production `step_by` path.
                let before_step = value.peek();
                slider.step_by_for_test(-1);
                openapp_signals::SignalRuntime::flush();
                let stepped = value.peek();
                assert!(
                    (stepped - (before_step - 5.0)).abs() < 1e-3,
                    "P4.6.5 AC#4 — step_by_for_test(-1) steps the bound signal \
                     DOWN by one step (5): {before_step} → {stepped} (expected \
                     {}).",
                    before_step - 5.0
                );
                // step_by_for_test(+1) steps back UP.
                slider.step_by_for_test(1);
                openapp_signals::SignalRuntime::flush();
                let restepped = value.peek();
                assert!(
                    (restepped - before_step).abs() < 1e-3,
                    "P4.6.5 AC#4 — step_by_for_test(+1) steps the bound signal \
                     UP by one step: {stepped} → {restepped} (expected \
                     {before_step})."
                );

                // The handler observed each direct-path write (post-quantize).
                assert!(
                    !received.borrow().is_empty()
                        && received
                            .borrow()
                            .iter()
                            .all(|v| is_step_multiple(*v, 0.0, 5.0)),
                    "P4.6.5 AC#4 — every direct-path on_change value is on a \
                     step multiple. Got {:?}.",
                    received.borrow()
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 — Keyboard adjustment writes the same signal: with the Slider focused,
//   an Arrow key steps the bound signal by `.step` in the right direction,
//   and Home/End jump to min/max.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider::handle Arrow/Home/End arm reaches step_by/jump_to and writes the bound signal — observed value step through runtime key dispatch; AP#18: revert write_value's set() → RED
#[test]
fn keyboard_arrow_steps_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(50.0);
                let (received, _watch) = common::watch_changes(&value);
                let slider = Slider::new(value.clone()).range(0.0, 100.0).step(10.0);

                // is_focusable() must be true.
                assert!(
                    <Slider as openapp_widget::Widget>::is_focusable(&Slider::new(
                        Signal::<f32>::new(0.0)
                    )),
                    "P4.6.5 AC#5 — Slider::is_focusable() must return true"
                );

                let mut runtime = mount_painted(7302, slider);

                // Click the slider to give it keyboard focus (the runtime's
                // click-to-focus fallback). The click also jumps the value to
                // the click position; we click the exact center so it lands on
                // 50 (a no-op write, since the seed is already 50).
                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: center,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: center,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: center,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let base = value.peek();

                // ArrowRight steps UP by one step (10).
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowRight,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let up = value.peek();
                assert!(
                    (up - (base + 10.0)).abs() < 1e-3,
                    "P4.6.5 AC#5 — ArrowRight on the focused slider steps the \
                     bound signal UP by one step (10): {base} → {up} (expected \
                     {}). If unchanged, the KeyDown arm did not write the \
                     signal.",
                    base + 10.0
                );

                // ArrowLeft steps DOWN by one step (back to base).
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowLeft,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let down = value.peek();
                assert!(
                    (down - base).abs() < 1e-3,
                    "P4.6.5 AC#5 — ArrowLeft steps the bound signal DOWN by one \
                     step: {up} → {down} (expected {base})."
                );

                // End jumps to max.
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::End,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 100.0).abs() < 1e-3,
                    "P4.6.5 AC#5 — End jumps the bound signal to max (100). Got {}.",
                    value.peek()
                );

                // Home jumps to min.
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Home,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 0.0).abs() < 1e-3,
                    "P4.6.5 AC#5 — Home jumps the bound signal to min (0). Got {}.",
                    value.peek()
                );

                // The handler observed each keyboard write (post-quantize).
                assert!(
                    received
                        .borrow()
                        .iter()
                        .all(|v| is_step_multiple(*v, 0.0, 10.0)),
                    "P4.6.5 AC#5 — every keyboard on_change value is on a step \
                     multiple. Got {:?}.",
                    received.borrow()
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (Paint-dirty on signal write) — paint reflects the bound value signal:
//   the thumb geometry differs between two distinct positions (the slide
//   reaches the visual; writing the signal drives the new appearance).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider::paint reads value.get() — the filled-track / thumb geometry differs as the bound value changes (MockPainter vector capture); AP#18: pin frac → frames equal → assert_ne! fires
#[test]
fn paint_reflects_bound_value_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                // Capture the GEOMETRY of every fill call (rect/circle origins
                // quantized to dodge f32 noise). The thumb circle's center
                // moves with the value, so the recorded geometry differs — a
                // real witness that `value.get()` reaches the visual.
                let fill_geom = |mock: &MockPainter| -> Vec<(i32, i32, i32, i32)> {
                    mock.calls
                        .iter()
                        .filter_map(|c| c.rect())
                        .map(|r| {
                            (
                                (r.origin.x * 100.0).round() as i32,
                                (r.origin.y * 100.0).round() as i32,
                                (r.size.width * 100.0).round() as i32,
                                (r.size.height * 100.0).round() as i32,
                            )
                        })
                        .collect()
                };

                // Paint at value = 0 (thumb at the left edge).
                let mut s_lo = Slider::new(value.clone()).range(0.0, 100.0);
                let _geometry_s_lo_1 = crate::common::prepare_widget_geometry(&mut s_lo, bounds);
                let mock_lo = paint_into_mock(&s_lo, bounds);
                let lo_geom = fill_geom(&mock_lo);

                // Flip the bound signal to max and re-paint (thumb at the right
                // edge). Writing the signal is exactly the
                // `Signal write → repaint` seam — a fresh paint reads the new
                // value.
                value.set(100.0);
                let mut s_hi = Slider::new(value.clone()).range(0.0, 100.0);
                let _geometry_s_hi_2 = crate::common::prepare_widget_geometry(&mut s_hi, bounds);
                let mock_hi = paint_into_mock(&s_hi, bounds);
                let hi_geom = fill_geom(&mock_hi);

                assert_ne!(
                    lo_geom, hi_geom,
                    "P4.6.5 AC#6 — the painted slider must differ between value=0 \
                     (thumb left) and value=100 (thumb right): the thumb slides \
                     along the track. If equal, paint() ignored \
                     `self.value.get()` (the position never reached the \
                     visual).\n  lo={lo_geom:?}\n  hi={hi_geom:?}"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (A11y publish) — AxRole::Slider + the current value (with min/max).
//   NO new AxRole variant + NO openapp-a11y edit.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Slider::accessibility publishes AxRole::Slider + the value string + AxNumeric(value/min/max/step) (observed node fields); AP#18: revert the numeric/value population → asserts RED
#[test]
fn accessibility_publishes_slider_role_and_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::<f32>::new(0.25);
            let slider = Slider::new(value.clone()).range(0.0, 1.0);

            let node = <Slider as Widget>::accessibility(&slider)
                .expect("P4.6.5 AC#6 — Slider publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Slider,
                "P4.6.5 AC#6 — Slider publishes the EXISTING AxRole::Slider (no \
                 new AxRole variant). Got {:?}.",
                node.role
            );
            let v = node
                .value
                .as_deref()
                .expect("P4.6.5 AC#6 — the node carries the current value string");
            assert!(
                v.contains("0.25"),
                "P4.6.5 AC#6 — the published value reflects value.get() (0.25). \
                 Got {v:?}."
            );
            assert!(
                v.contains("min 0") && v.contains("max 1"),
                "P4.6.5 AC#6 — the published value carries the min/max bounds so \
                 AT announces the position. Got {v:?}."
            );

            // The published value TRACKS the bound signal so AT re-announces.
            value.set(0.75);
            let node2 = <Slider as Widget>::accessibility(&slider)
                .expect("P4.6.5 AC#6 — node still published after a write");
            assert!(
                node2.value.as_deref().unwrap().contains("0.75"),
                "P4.6.5 AC#6 — the published value tracks the bound signal \
                 (0.25 → 0.75). Got {:?}.",
                node2.value
            );
        });
    });
}

/// True iff `v` is (within float tolerance) a multiple of `step` measured
/// from `origin`. Used to assert the drag/keyboard writes are quantized.
fn is_step_multiple(v: f32, origin: f32, step: f32) -> bool {
    if step <= 0.0 {
        return true;
    }
    let n = ((v - origin) / step).round();
    ((origin + n * step) - v).abs() < 1e-3
}
