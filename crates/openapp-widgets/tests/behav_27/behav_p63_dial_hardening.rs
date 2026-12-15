//! Phase 6.3 **Dial hardening** — band-aid-immune RED→GREEN regression
//! witnesses for the five confirmed `dial` bugs:
//!
//!   - **dial-p0-nan-range-clamp-panic** — `range(NaN, x)` / `range(x, NaN)` /
//!     `range(Inf, x)` poison `self.min`/`self.max` so the first pointer drag
//!     panics in `clamp_quantize` via `f32::clamp(NaN)` ("min > max, or either
//!     was NaN"). Fixed by finitizing the bounds in `range()` + a NaN-proof
//!     guard in `clamp_quantize`.
//!   - **dial-p1-step-inf-nan-poison** — `step(Inf)` makes every drag write
//!     `NaN` into the caller's bound signal (`steps * Inf == NaN`). Fixed by
//!     requiring a FINITE positive step in the quantize branch.
//!   - **dial-p2-focusable-no-keyboard** — the dial publishes a focusable
//!     `AxRole::Slider` but handled ZERO keyboard input (WCAG 2.1.1 gap). Fixed
//!     by a KeyDown arm (Arrow / Page / Home / End) routed through the same
//!     clamp+quantize+write path as a drag.
//!   - **dial-p2-center-click-jumps-to-0833** — a press on the EXACT center
//!     (`atan2(0,0) == 0`) snapped the value to ~0.833. Fixed by a center
//!     dead-zone that makes a center/near-center press a no-op.
//!   - **dial-p3-nan-value-indicator-vanishes** — a `NaN` value in the bound
//!     signal made `paint` compute `(NaN, NaN)` indicator coords so the lit
//!     indicator silently disappeared. Fixed by finitizing `fraction_of`.
//!
//! All assertions are BEHAVIORAL and band-aid-immune: they drive the SAME
//! production paths (`Runtime::dispatch_event`, `Renderable::paint` into a
//! `MockPainter`, the `*_for_test` seams that wrap the private `drag_to` /
//! `step_by` / `jump_to`) and read REAL state (the bound `Signal<f32>` via
//! `peek()`, the recorded `fill_rrect` op-stream geometry). Reverting any of
//! the five fixes re-REDs the matching test (verified by neutering each fix).
//!
//! Mirrors the `dial_indicator_angle_pixel_behavioral.rs` harness (on_main,
//! with_primed_prefs, mount_painted, MockPainter) + the `slider_behavior.rs`
//! keyboard-dispatch idiom + the `fuzz_s3_drag_snap_math.rs` proptest idiom.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{dial, Dial};

use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// A square surface that comfortably holds the 64px-diameter dial.
const SURFACE: f32 = 96.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked `SignalScope` so its cached thread-local handle's owning
/// scope never drops — `Dial::paint` reads
/// `AccessibilityPreferences::signal().get()`. Mirrors the
/// `dial_indicator_angle_pixel_behavioral.rs` `with_primed_prefs` helper.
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
/// is dispatched. The self-managing prod-mount path — NO `finalize()`, NO
/// reactive node. Mirrors `dial_indicator_angle_pixel_behavioral.rs`.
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

// ═════════════════════════════════════════════════════════════════════════
// dial-p0-nan-range-clamp-panic — a non-finite range bound must NOT panic the
//   first drag (it formerly reached `f32::clamp(NaN)`), and the resolved value
//   must be FINITE and in a sane domain.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_nan_range_drag_does_not_panic_and_resolves_finite() {
    on_main(|| {
        with_primed_prefs(|| {
            // Each of the three poisoning orderings: range(NaN, 5), range(5,
            // NaN), range(Inf, 0). Pre-fix EVERY one panics on the first
            // in-bounds press at `raw.clamp(lo, hi)`.
            let cases: &[(f32, f32, &str)] = &[
                (f32::NAN, 5.0, "range(NaN, 5.0)"),
                (5.0, f32::NAN, "range(5.0, NaN)"),
                (f32::INFINITY, 0.0, "range(Inf, 0.0)"),
                (0.0, f32::NEG_INFINITY, "range(0.0, -Inf)"),
            ];
            for &(lo, hi, label) in cases {
                let scope = SignalScope::new();
                scope.run(|| {
                    let value = Signal::<f32>::new(0.5);
                    // A +step variant too — the quantize branch also clamps.
                    let mut d = dial(value.clone()).range(lo, hi).step(0.5);

                    let bounds = surface_bounds();
                    let _geometry_d_0 = crate::common::prepare_widget_geometry(&mut d, bounds);
                    let _ = paint_into_mock(&d, bounds); // populate cached_bounds

                    let center = SURFACE * 0.5;
                    // Press above center (a real angular position, not the
                    // dead-zone) so the drag path reaches clamp_quantize.
                    let press = openapp_geo::space::Point::new(center, center - 30.0);
                    // catch_unwind: pre-fix this panics inside `f32::clamp`.
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        d.drag_to_for_test(press);
                        openapp_signals::SignalRuntime::flush();
                        value.peek()
                    }));
                    let resolved = result.unwrap_or_else(|_| {
                        panic!(
                            "p63 dial-p0: a drag on a Dial with {label} PANICKED (formerly \
                             f32::clamp(NaN): 'min > max, or either was NaN'). range() must \
                             finitize the bounds before they reach clamp_quantize."
                        )
                    });
                    assert!(
                        resolved.is_finite(),
                        "p63 dial-p0: a drag on a Dial with {label} resolved to a NON-finite \
                         value ({resolved}); the finitized domain must produce a finite value."
                    );
                });
            }
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dial-p1-step-inf-nan-poison — step(Inf) must NOT write NaN into the caller's
//   bound signal on a drag (formerly `steps * Inf == NaN` poisoned it forever).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_inf_step_drag_keeps_signal_finite() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.5);
                let mut d = dial(value.clone()).range(0.0, 1.0).step(f32::INFINITY);

                let bounds = surface_bounds();
                let _geometry_d_1 = crate::common::prepare_widget_geometry(&mut d, bounds);
                let _ = paint_into_mock(&d, bounds); // populate cached_bounds

                let center = SURFACE * 0.5;
                let press = openapp_geo::space::Point::new(center, center - 30.0);
                d.drag_to_for_test(press);
                openapp_signals::SignalRuntime::flush();

                let v = value.peek();
                assert!(
                    v.is_finite(),
                    "p63 dial-p1: step(Inf) wrote a NON-finite value ({v}) into the bound \
                     signal on a drag (steps * Inf == NaN). The quantize branch must require a \
                     FINITE positive step (an Inf step falls through to continuous)."
                );
                assert!(
                    (0.0..=1.0).contains(&v),
                    "p63 dial-p1: with step(Inf) treated as continuous, the drag value ({v}) \
                     must stay in the [0, 1] domain."
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dial-p2-focusable-no-keyboard — a focused dial MUST be keyboard-adjustable
//   (it publishes a focusable AxRole::Slider). Arrow steps, Page steps by ten,
//   Home/End jump to min/max — driven through Runtime::dispatch_event.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_keyboard_arrows_home_end_step_the_bound_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(50.0);
                let (received, _watch) = common::watch_changes(&value);
                let d = dial(value.clone())
                    .range(0.0, 100.0)
                    .step(10.0);

                // is_focusable() must be true (the keyboard precondition).
                assert!(
                    <Dial as openapp_widget::Widget>::is_focusable(&dial(Signal::<f32>::new(
                        0.0
                    ))),
                    "p63 dial-p2: Dial::is_focusable() must return true"
                );

                let mut runtime = mount_painted(9120, d);

                // Click the EXACT center to give the dial keyboard focus (the
                // runtime's click-to-focus fallback). With the dead-zone fix a
                // center press is a no-op write, so the value stays at 50.
                let center = openapp_geo::space::Point::new (
                     SURFACE * 0.5,
                     SURFACE * 0.5,
                );
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                    pos: center,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseDown {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseUp {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let base = value.peek();
                assert!(
                    (base - 50.0).abs() < 1e-3,
                    "p63 dial-p2 precondition: the center-click focus press must be a no-op \
                     (dead-zone), leaving the seed at 50. Got {base}."
                );

                // ArrowUp steps UP by one step (10).
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }.build());
                openapp_signals::SignalRuntime::flush();
                let up = value.peek();
                assert!(
                    (up - 60.0).abs() < 1e-3,
                    "p63 dial-p2: ArrowUp on the focused dial must step the bound signal UP by \
                     one step (50 → 60). Got {up}. If unchanged, handle() has no KeyDown arm."
                );

                // ArrowDown steps DOWN by one step (back to 50).
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }.build());
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 50.0).abs() < 1e-3,
                    "p63 dial-p2: ArrowDown steps the bound signal DOWN by one step (→ 50). Got {}.",
                    value.peek()
                );

                // PageUp steps by ten steps (10 * 10 = 100, clamped to max).
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown {
                    key: Key::PageUp,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }.build());
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 100.0).abs() < 1e-3,
                    "p63 dial-p2: PageUp steps by ten quantization steps (clamped to max 100). Got {}.",
                    value.peek()
                );

                // Home jumps to min.
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown {
                    key: Key::Home,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }.build());
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 0.0).abs() < 1e-3,
                    "p63 dial-p2: Home jumps the bound signal to min (0). Got {}.",
                    value.peek()
                );

                // End jumps to max.
                let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown {
                    key: Key::End,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }.build());
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - 100.0).abs() < 1e-3,
                    "p63 dial-p2: End jumps the bound signal to max (100). Got {}.",
                    value.peek()
                );

                // on_change fired on the keyboard write-backs (post-quantize).
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !received.borrow().is_empty(),
                    "p63 dial-p2: on_change must fire on the keyboard write-backs. AP#18: \
                     reverting the value.set in step_by/jump_to leaves it unfired."
                );

                drop(runtime);
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dial-p2 keyboard — the CONTINUOUS-dial case (no .step()): Arrow still adjusts
//   by the default minor fraction of the range (it must not be a no-op).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_keyboard_arrow_adjusts_continuous_dial_by_default_step() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.5);
                // No .step() → continuous; the keyboard uses the default minor
                // fraction of the [0, 1] range.
                let d = dial(value.clone()).range(0.0, 1.0);

                let before = value.peek();
                d.step_by_for_test(1);
                openapp_signals::SignalRuntime::flush();
                let after = value.peek();
                assert!(
                    after > before && after.is_finite(),
                    "p63 dial-p2: ArrowUp on a CONTINUOUS dial (no .step()) must still increase \
                     the value by a default minor step ({before} → {after}), not be a no-op."
                );
                d.step_by_for_test(-1);
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - before).abs() < 1e-3,
                    "p63 dial-p2: ArrowDown undoes the continuous default step ({} → {before}).",
                    after
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dial-p2-center-click-jumps-to-0833 — a press on the EXACT center must be a
//   no-op (atan2(0,0) formerly snapped to ~0.833).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_center_click_is_noop_not_jump_to_0833() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.5);
                let (received, _watch) = common::watch_changes(&value);
                let mut d = dial(value.clone()).range(0.0, 1.0);

                let bounds = surface_bounds();
                let _geometry_d_2 = crate::common::prepare_widget_geometry(&mut d, bounds);
                let _ = paint_into_mock(&d, bounds); // populate cached_bounds

                // The EXACT center of the 96×96 surface.
                let exact_center = openapp_geo::space::Point::new(SURFACE * 0.5, SURFACE * 0.5);
                d.drag_to_for_test(exact_center);
                openapp_signals::SignalRuntime::flush();
                let v = value.peek();
                assert!(
                    (v - 0.5).abs() < 1e-3,
                    "p63 dial-p3 (center-click): a press on the EXACT center must be a NO-OP \
                     (keep the current value 0.5), not snap to atan2(0,0)'s arbitrary ~0.833. \
                     Got {v}."
                );
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    received.borrow().is_empty(),
                    "p63 dial-p3 (center-click): a no-op center press must NOT fire on_change. \
                     Got {:?}.",
                    received.borrow()
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dial-p3-nan-value-indicator-vanishes — a NaN value in the bound signal must
//   NOT produce a NaN-origin indicator rect (formerly the indicator painted at
//   (NaN, NaN) and silently vanished). The recorded fill_rrect rects must all
//   have FINITE origin/size.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn p63_dial_nan_value_indicator_has_finite_coords() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<f32>::new(0.0);
                let mut d = dial(value.clone()).range(0.0, 100.0);

                let bounds = surface_bounds();
                // An external writer poisons the shared signal with NaN.
                value.set(f32::NAN);
                let _geometry_d_3 = crate::common::prepare_widget_geometry(&mut d, bounds);
                let mock = paint_into_mock(&d, bounds);

                let rects: Vec<Rect> = mock.rect_fill_calls().map(|(r, _)| r).collect();
                assert!(
                    !rects.is_empty(),
                    "p63 dial-p3: paint must still record the indicator + track rects with a NaN \
                     value (the indicator must not vanish)."
                );
                for r in &rects {
                    assert!(
                        r.origin.x.is_finite()
                            && r.origin.y.is_finite()
                            && r.size.width.is_finite()
                            && r.size.height.is_finite(),
                        "p63 dial-p3: a NaN bound value produced a NON-finite indicator rect \
                         {r:?} (it would paint at (NaN, NaN) and silently disappear). \
                         fraction_of must finitize a non-finite value to pin the indicator at min."
                    );
                }
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Property tests — the clamp_quantize / fraction_of finiteness invariants and
//   the angle round-trip, over ADVERSARIAL float inputs (incl. NaN/Inf).
// ═════════════════════════════════════════════════════════════════════════

/// A generator that mixes finite floats with the special values that trip the
/// finiteness invariants.
fn any_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        50 => -1.0e6f32..1.0e6,
        4 => Just(f32::NAN),
        4 => Just(f32::INFINITY),
        4 => Just(f32::NEG_INFINITY),
        2 => Just(0.0f32),
    ]
}

#[test]
fn prop_dial_drag_is_always_finite_and_in_domain() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut runner = crate::common::property_runner!(Config {
                cases: 512,
                ..Config::default()
            });
            runner
                .run(
                    &(
                        any_f32(),       // min
                        any_f32(),       // max
                        any_f32(),       // step
                        0.0f32..SURFACE, // press x
                        0.0f32..SURFACE, // press y
                    ),
                    |(min, max, step, px, py)| {
                        let scope = SignalScope::new();
                        scope.run(|| {
                            let seed = 0.5f32;
                            let value = Signal::<f32>::new(seed);
                            // Construct THROUGH the public builders so the
                            // range-swap + finitization are part of the
                            // property (the dial-p0 reachability path).
                            let mut d = dial(value.clone()).range(min, max).step(step);
                            let bounds = surface_bounds();
                            let _geometry_d_4 =
                                crate::common::prepare_widget_geometry(&mut d, bounds);
                            let _ = paint_into_mock(&d, bounds);

                            // The drag must NEVER panic (no f32::clamp(NaN)) ...
                            d.drag_to_for_test(openapp_geo::space::Point::new(px, py));
                            openapp_signals::SignalRuntime::flush();
                            let v = value.peek();
                            // ... and the resolved value is finite and EITHER
                            // within the (finitized, well-ordered) domain OR the
                            // unchanged seed (a press inside the center dead-zone
                            // is a no-op — it returns the current value, which
                            // may itself sit outside a degenerate lo==hi domain).
                            // range() maps a non-finite min/max to 0.0/1.0.
                            // All numeric controls reset the whole invalid domain.
                            let (lo, hi) = if !(min.is_finite() && max.is_finite()) {
                                (0.0, 1.0)
                            } else if min <= max {
                                (min, max)
                            } else {
                                (max, min)
                            };
                            prop_assert!(
                                v.is_finite(),
                                "drag wrote a non-finite value {v} (min={min}, max={max}, \
                                 step={step})"
                            );
                            let in_domain = v >= lo - 1e-2 && v <= hi + 1e-2;
                            let dead_zone_noop = v == seed;
                            prop_assert!(
                                in_domain || dead_zone_noop,
                                "drag value {v} outside the finitized domain [{lo}, {hi}] and \
                                 not the dead-zone no-op seed ({seed}) (min={min}, max={max}, \
                                 step={step})"
                            );
                            Ok(())
                        })
                    },
                )
                .expect("prop_dial_drag_is_always_finite_and_in_domain failed");
        });
    });
}

#[test]
fn prop_dial_keyboard_step_is_always_finite_and_in_domain() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut runner = crate::common::property_runner!(Config {
                cases: 512,
                ..Config::default()
            });
            runner
                .run(
                    &(any_f32(), any_f32(), any_f32(), -12i32..12),
                    |(min, max, step, delta)| {
                        let scope = SignalScope::new();
                        scope.run(|| {
                            let value = Signal::<f32>::new(0.0);
                            let d = dial(value.clone()).range(min, max).step(step);
                            // The keyboard step path must never write NaN/Inf or
                            // leave the domain (the dial-p1 + dial-p2 invariant).
                            d.step_by_for_test(delta);
                            openapp_signals::SignalRuntime::flush();
                            let v = value.peek();
                            // All numeric controls reset the whole invalid domain.
                            let (lo, hi) = if !(min.is_finite() && max.is_finite()) {
                                (0.0, 1.0)
                            } else if min <= max {
                                (min, max)
                            } else {
                                (max, min)
                            };
                            prop_assert!(
                                v.is_finite(),
                                "keyboard step wrote a non-finite value {v} (min={min}, \
                                 max={max}, step={step}, delta={delta})"
                            );
                            prop_assert!(
                                v >= lo - 1e-2 && v <= hi + 1e-2,
                                "keyboard step value {v} outside [{lo}, {hi}]"
                            );
                            Ok(())
                        })
                    },
                )
                .expect("prop_dial_keyboard_step_is_always_finite_and_in_domain failed");
        });
    });
}

#[test]
fn prop_dial_indicator_center_is_finite_for_any_value() {
    on_main(|| {
        with_primed_prefs(|| {
            let mut runner = crate::common::property_runner!(Config {
                cases: 512,
                ..Config::default()
            });
            runner
                .run(
                    &(any_f32(), -1.0e6f32..1.0e6, -1.0e6f32..1.0e6),
                    |(v, a, b)| {
                        let scope = SignalScope::new();
                        scope.run(|| {
                            // Finite, well-ordered range from two finite floats.
                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                            let value = Signal::<f32>::new(0.0);
                            let mut d = dial(value).range(lo, hi);
                            let bounds = surface_bounds();
                            let _geometry_d_5 =
                                crate::common::prepare_widget_geometry(&mut d, bounds);
                            let _ = paint_into_mock(&d, bounds);

                            // The indicator center (a pure fn of fraction_of) must
                            // be FINITE for ANY value, incl. NaN/Inf — the
                            // dial-p3 invariant (a NaN value pins to min, not
                            // (NaN, NaN)).
                            let c = d.indicator_center_for_test(v);
                            prop_assert!(
                                c.x.is_finite() && c.y.is_finite(),
                                "indicator center {c:?} non-finite for value {v} over \
                                 [{lo}, {hi}]"
                            );
                            Ok(())
                        })
                    },
                )
                .expect("prop_dial_indicator_center_is_finite_for_any_value failed");
        });
    });
}
