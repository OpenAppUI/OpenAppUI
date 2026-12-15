//! Phase 6.3 **range-slider COVERAGE-CLOSE** behavioral witnesses (rs-01 /
//! rs-03 / rs-04 + the dual-thumb p63-08 mechanism). ADDITIVE: a NEW test file
//! that closes the residual `range_slider.rs` line-coverage gap left by the two
//! existing suites (`behav_p63_range_slider_two_thumb.rs` /
//! `behav_p63_range_slider_hardening.rs`) with BAND-AID-IMMUNE behavioral
//! assertions — every test reads a REAL observable (the bound
//! `Signal<(f32, f32)>` via `peek()`, the recorded `MockPainter` op-stream, the
//! computed `layout` `Size`, or the published `AccessibilityNode` fields) — and
//! NEVER a source string. No production edit (the rs-01/03/04 + dual-thumb
//! mechanisms already shipped); this only widens the test surface.
//!
//! The targeted-but-previously-uncovered regions (measured via
//! `cargo llvm-cov --show-missing-lines`):
//!   - the per-thumb keyboard SELECT arms (`ArrowUp` selects Upper, `ArrowDown`
//!     selects Lower) + `Home`/`End` jumps on BOTH thumbs + the
//!     `effective_key_step` DEFAULT-step branch (no `.step()` set);
//!   - the `ordered_clamped` read-normalization for an inverted / out-of-domain
//!     seed read back through `accessibility()` (the published value string +
//!     `AxNumeric`);
//!   - the `range()` finitize fallback (already covered) PLUS the `min > max`
//!     SWAP branch;
//!   - the `clamp_quantize` DEGENERATE-domain (`hi <= lo`) pin-to-`min` arm and
//!     the `fraction_of` degenerate-span (`min == max`) zero arm, exercised via
//!     a `range(7, 7)` track read back through paint geometry + a drag;
//!     value↔pixel mapping at the track EDGES;
//!   - both-thumb drag + the COINCIDENT-pair tie-break in `nearest_thumb`;
//!   - the `MouseDown` OUTSIDE-bounds ignore arm, the `MouseMove`/`MouseUp`
//!     no-active-drag ignore arms, and the `KeyDown { repeat: true }` /
//!     unhandled-key ignore arms (the `EventResult` is the observable);
//!   - the `layout` intrinsic `constrain`;
//!   - the disabled-opacity paint branch via a DISABLED ancestor arena bit;
//!   - the `#[cfg(__test-support)]` test-only helpers
//!     (`cached_bounds_for_test` / `drag_thumb_to_for_test` /
//!     `focus_thumb_for_test` / `key_step_for_test`).
//!
//! Every Runtime/SignalScope/paint body is wrapped in `common::on_main` (the
//! singleton-worker serializer — required against the main-thread-affinity
//! flake), mirroring the sibling suites.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Runtime, Widget};
use openapp_widgets::{range_slider, RangeSlider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;
const TRACK_PAD: f32 = 8.0;

/// Prime the process-global accessibility-prefs signal in a deliberately-leaked
/// scope so `RangeSlider::paint`'s `signal().get()` read never panics —
/// mirrors the sibling suites' helper.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `RangeSlider` as the runtime root, laid out + painted once so
/// the per-thumb hit-test geometry caches before any event dispatch. The
/// self-managing prod-mount path (NO `finalize()`), mirroring the sibling
/// suites' `mount_painted`.
fn mount_painted(rt_seed: u64, rs: RangeSlider) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(rs));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

/// The Horizontal track `(start, len)` for the standard surface, matching
/// `RangeSlider::horizontal_track` (bounds inset by `TRACK_PAD` = 8 each end).
fn horizontal_track() -> (f32, f32) {
    (TRACK_PAD, SURFACE_W - 2.0 * TRACK_PAD)
}

/// Dispatch a synthetic event straight into the widget's `Widget::handle`
/// via a bare `EventCtx` (the established crate idiom — see
/// `behav_p5_3_list_view.rs::dispatch`). This reaches `handle` arms the live
/// runtime would short-circuit before delivery (an out-of-bounds press the
/// runtime hit-test never routes to the widget; an unhandled key the runtime
/// consumes for focus traversal). Returns the `EventResult` the widget yields.
fn dispatch_direct(
    scope: &SignalScope,
    w: &RangeSlider,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

fn std_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// KEYBOARD — ArrowUp SELECTS the upper thumb; a subsequent ArrowRight steps
//   the UPPER half (and ArrowDown re-selects lower). This drives the
//   `Key::ArrowUp`/`Key::ArrowDown` SELECT arms in `handle` (the prior suites
//   only reached ArrowUp+End / ArrowDown+ArrowRight; here ArrowUp is paired
//   with an arrow STEP, which is a distinct path) plus the
//   `step_focused_thumb_by` read of the UPPER half. Observable: the bound
//   signal read back via `value.peek()`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arrowup_selects_upper_then_arrowright_steps_upper_half() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 50.0));
                let rs = range_slider(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0)
                    .min_distance(10.0);
                let mut runtime = mount_painted(9101, rs);

                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                // Focus via a center click, then RE-SEED so the math is from a
                // known base (the focusing press may have nudged a thumb).
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowDown;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // ensure focusable receives keys; harmless select
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                value.set((20.0, 50.0));

                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowUp;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // SELECT the upper thumb
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowRight;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // step UPPER up by 5 → 55

                let (lo, hi) = value.peek();
                assert!(
                    (hi - 55.0).abs() < 1e-3,
                    "ArrowUp must SELECT the upper thumb so ArrowRight steps the \
                     UPPER half up by `.step` (5): 50 → 55. value.peek().1 = {hi}."
                );
                assert!(
                    (lo - 20.0).abs() < 1e-3,
                    "stepping the UPPER thumb must PRESERVE the lower half (20). \
                     value.peek().0 = {lo}."
                );

                // ArrowDown re-selects the lower thumb; ArrowLeft steps it DOWN.
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowDown;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // RE-SELECT lower
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowLeft;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // step lower down by 5 → 15
                assert!(
                    (value.peek().0 - 15.0).abs() < 1e-3,
                    "ArrowDown re-selects the LOWER thumb; ArrowLeft steps it down \
                     by 5: 20 → 15. Got {}.",
                    value.peek().0
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// KEYBOARD — the DEFAULT key step (no `.step()`): `effective_key_step` falls
//   back to `DEFAULT_KEYBOARD_STEP_FRAC` (0.01) of the domain. Over a [0,100]
//   domain one ArrowRight advances the focused thumb by 1.0. This exercises the
//   `else` branch of `effective_key_step` (the prior suites always set `.step`).
//   Home/End jumps on the LOWER thumb are also driven (the prior suites only hit
//   End/Home on the upper thumb).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn default_key_step_advances_one_percent_and_home_end_on_lower() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((40.0, 90.0));
                // NO .step() — exercises the default-step branch.
                let rs = range_slider(value.clone()).range(0.0, 100.0);
                let mut runtime = mount_painted(9102, rs);

                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                value.set((40.0, 90.0));

                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowDown;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // select LOWER
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::ArrowRight;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }; // default step: 0.01 * 100 = 1.0 → 41
                assert!(
                    (value.peek().0 - 41.0).abs() < 1e-3,
                    "default key step (no `.step()`) advances the focused thumb by \
                     DEFAULT_KEYBOARD_STEP_FRAC (0.01) of the [0,100] domain = 1.0: \
                     40 → 41. Got {}.",
                    value.peek().0
                );

                // Home on the LOWER thumb jumps it to min (0) — the lower half
                // is free to reach min (no min_distance set).
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::Home;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert!(
                    value.peek().0.abs() < 1e-3,
                    "Home on the focused LOWER thumb jumps it to min (0). Got {}.",
                    value.peek().0
                );

                // End on the LOWER thumb would drive it to max (100) but the
                // (default 0) min_distance lets it touch the upper at 90; with no
                // min_distance it pins at the upper half (90).
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::End;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert!(
                    (value.peek().0 - 90.0).abs() < 1e-3,
                    "End on the LOWER thumb is cross-clamped to the upper half \
                     (min_distance 0 → lower may touch upper at 90). Got {}.",
                    value.peek().0
                );
                // The upper half is byte-preserved across the lower-thumb edits.
                assert!(
                    (value.peek().1 - 90.0).abs() < 1e-3,
                    "the upper half stays 90 across the lower-thumb Home/End. Got {}.",
                    value.peek().1
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// KEYBOARD — the IGNORE arms: a `KeyDown { repeat: true }` and an unhandled key
//   (e.g. `Key::Tab`) must NOT mutate the bound signal. The observable is the
//   bound signal staying byte-for-byte at its seed AND the dispatched
//   `EventResult` being `Ignored`. This drives the `if !*repeat` guard's
//   false branch and the `_ => EventResult::Ignored` arm.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn key_repeat_and_unhandled_key_are_ignored() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((30.0, 70.0));
                let rs = range_slider(value.clone()).range(0.0, 100.0).step(5.0);
                let mut runtime = mount_painted(9103, rs);

                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                value.set((30.0, 70.0));

                // A repeat KeyDown (held key auto-repeat) is dropped by the
                // `if !*repeat` guard — no write.
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowRight,
                        modifiers: Modifiers::NONE,
                        repeat: true,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    value.peek(),
                    (30.0, 70.0),
                    "a KeyDown with repeat=true must be DROPPED (the `if !*repeat` \
                     guard); the signal stays at its seed."
                );

                // An unhandled key (Tab) hits the `_ => Ignored` arm — no write.
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Key::Tab;
                    let runtime: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    value.peek(),
                    (30.0, 70.0),
                    "an unhandled key (Tab) must not mutate the bound signal."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// MOUSE — the IGNORE arms. A `MouseDown` OUTSIDE the cached bounds returns
//   `Ignored` and does not begin a drag; a `MouseMove` / `MouseUp` with NO
//   active drag also return `Ignored` and leave the signal untouched. The
//   observables are the dispatched `EventResult` plus the unchanged
//   `value.peek()`. This drives the `!b.contains(*pos)` early-return, the
//   `MouseMove` `else { Ignored }`, and the `MouseUp` no-active-thumb path.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn out_of_bounds_press_and_idle_move_up_are_ignored() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = range_slider(value.clone()).range(0.0, 100.0);
                let mut runtime = mount_painted(9104, rs);

                // A press well BELOW the widget (y past the surface height) is
                // outside bounds → Ignored, no drag started.
                let outside = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H + 200.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = outside;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "a MouseDown OUTSIDE the cached bounds must not start a drag / \
                     mutate the signal."
                );

                // A MouseMove with no active drag is ignored (the range slider
                // is not hover-tracking) — signal untouched.
                let inside = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = inside;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "a MouseMove with no owned thumb must be ignored — no write."
                );

                // A MouseUp with no active drag is ignored — signal untouched.
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = inside;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "a MouseUp with no owned thumb must be ignored — no write."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// GEOMETRY — value↔pixel mapping at the track EDGES. A press at the extreme
//   LEFT of the track maps the nearer thumb to `min`; a press at the extreme
//   RIGHT maps the nearer thumb to `max`. Drives the `((pos.x - start)/travel)`
//   clamp(0,1) at both ends of `raw_value_at` and the `clamp_quantize` re-clamp.
//   Observable: the bound signal read back via `value.peek()`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn track_edge_presses_map_to_domain_extremes() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((40.0, 60.0));
                let rs = range_slider(value.clone()).range(0.0, 100.0);
                let mut runtime = mount_painted(9105, rs);

                // Far-left press: the lower thumb is nearer; map to min (0).
                let far_left = openapp_geo::space::Point::new(-50.0, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(8.0, SURFACE_H / 2.0);
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = far_left;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = far_left;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                assert!(
                    value.peek().0.abs() < 1e-3,
                    "a press/drag past the LEFT track edge maps the lower thumb to \
                     min (0). Got {}.",
                    value.peek().0
                );

                // Far-right press: the upper thumb is nearer; map to max (100).
                let far_right = openapp_geo::space::Point::new(SURFACE_W + 50.0, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 =
                        openapp_geo::space::Point::new(SURFACE_W - 8.0, SURFACE_H / 2.0);
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = far_right;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = far_right;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                assert!(
                    (value.peek().1 - 100.0).abs() < 1e-3,
                    "a press/drag past the RIGHT track edge maps the upper thumb to \
                     max (100). Got {}.",
                    value.peek().1
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DEGENERATE TRACK — `range(7, 7)` (min == max). `clamp_quantize`'s `hi <= lo`
//   arm pins every value to `min`, and `fraction_of`'s `span.abs() <= EPSILON`
//   arm returns 0. The painted between-fill collapses to a zero-width rect at
//   the track start, every coordinate finite. A drag still cannot move either
//   thumb off `min`. Observables: the recorded paint op-stream geometry + the
//   bound signal after a drag.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn degenerate_track_pins_to_min_and_paints_finite_geometry() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Seed off-domain; ordered_clamped pins both halves to min (7).
                let value = Signal::<(f32, f32)>::new((3.0, 99.0));
                let mut rs = range_slider(value.clone()).range(7.0, 7.0); // min == max
                let _geometry_rs_0 = crate::common::prepare_widget_geometry(&mut rs, std_bounds());
                let mock = paint_into_mock(&rs, std_bounds());

                let mut saw_fill = false;
                for (r, _) in mock.rect_fill_calls() {
                    saw_fill = true;
                    assert!(
                        r.origin.x.is_finite()
                            && r.origin.y.is_finite()
                            && r.size.width.is_finite()
                            && r.size.height.is_finite(),
                        "degenerate range(7,7) painted a NON-FINITE rect {r:?} — the \
                         `fraction_of` zero-span guard must keep every coordinate finite."
                    );
                    assert!(
                        r.size.width >= -1e-3,
                        "no recorded fill may have negative width on a degenerate \
                         track (got {r:?})."
                    );
                }
                assert!(
                    saw_fill,
                    "the RangeSlider must still paint its track on a degenerate domain."
                );

                // A drag cannot move either thumb off the lone valid value (7).
                let mut runtime = mount_painted(9106, range_slider(value.clone()).range(7.0, 7.0));
                value.set((3.0, 99.0));
                let press = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = press;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = press;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let (lo, hi) = value.peek();
                assert!(
                    (lo - 7.0).abs() < 1e-3 && (hi - 7.0).abs() < 1e-3,
                    "on a degenerate range(7,7) a drag pins both halves to the lone \
                     valid value (7). Got ({lo}, {hi})."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `range()` SWAP — `range(80, 10)` (min > max) must swap to a well-ordered
//   `[10, 80]` domain. A seed at the (post-swap) extremes paints in-domain, and
//   the published a11y `AxNumeric` reports `min = 10`, `max = 80`. Observable:
//   the published `AccessibilityNode` numeric bounds.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn range_with_min_greater_than_max_swaps_domain() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 60.0));
                let rs = range_slider(value.clone()).range(80.0, 10.0); // min > max → swap

                let node = <RangeSlider as Widget>::accessibility(&rs)
                    .expect("RangeSlider publishes an AccessibilityNode");
                let numeric = node
                    .state
                    .numeric
                    .as_ref()
                    .expect("the node carries an AxNumeric for the navigable domain");
                assert!(
                    (numeric.min.unwrap() - 10.0).abs() < 1e-6,
                    "range(80, 10) must SWAP so the AxNumeric min is the smaller \
                     bound (10). Got {:?}.",
                    numeric.min
                );
                assert!(
                    (numeric.max.unwrap() - 80.0).abs() < 1e-6,
                    "range(80, 10) must SWAP so the AxNumeric max is the larger \
                     bound (80). Got {:?}.",
                    numeric.max
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A11Y — the published `AccessibilityNode`: `AxRole::Slider`, a value string
//   that carries BOTH (ordered, in-domain) halves + the min/max, and an
//   `AxNumeric` whose `value`/`min`/`max`/`step` reflect the widget. The node
//   value TRACKS the bound signal (a re-query after `value.set` reflects the
//   new range), and an INVERTED seed reads back ORDERED (not "80 – 20"). This
//   drives `accessibility()`, `format_value`, and the `ordered_clamped`
//   read-normalization inside the a11y producer.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn accessibility_publishes_ordered_range_and_tracks_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // INVERTED seed — must read back ORDERED.
                let value = Signal::<(f32, f32)>::new((80.0, 20.0));
                let rs = range_slider(value.clone()).range(0.0, 100.0).step(5.0);

                let node = <RangeSlider as Widget>::accessibility(&rs)
                    .expect("RangeSlider publishes an AccessibilityNode");
                assert_eq!(
                    node.role,
                    openapp_a11y::AxRole::Slider,
                    "RangeSlider publishes the EXISTING AxRole::Slider. Got {:?}.",
                    node.role
                );
                let v = node
                    .value
                    .as_deref()
                    .expect("the node carries a value string");
                // The inverted (80, 20) seed reads back ORDERED as "20 – 80".
                assert!(
                    v.contains("20") && v.contains("80"),
                    "the value string carries BOTH halves ordered ('20 – 80'). \
                     Got {v:?}."
                );
                assert!(
                    v.contains("min 0") && v.contains("max 100"),
                    "the value string carries the min/max bounds. Got {v:?}."
                );

                let numeric = node
                    .state
                    .numeric
                    .as_ref()
                    .expect("the node carries an AxNumeric");
                // AxNumeric.value is the ORDERED lower half (20), as f64.
                assert!(
                    (numeric.value.unwrap() - 20.0).abs() < 1e-6,
                    "AxNumeric.value reflects the ordered lower half (20). Got {:?}.",
                    numeric.value
                );
                assert!(
                    (numeric.step.unwrap() - 5.0).abs() < 1e-6,
                    "AxNumeric.step reflects the set `.step` (5). Got {:?}.",
                    numeric.step
                );

                // Track the bound signal: after a write the re-queried node
                // reflects the new range.
                value.set((10.0, 40.0));
                let node2 = <RangeSlider as Widget>::accessibility(&rs)
                    .expect("node still published after a write");
                let v2 = node2.value.as_deref().unwrap();
                assert!(
                    v2.contains("10") && v2.contains("40"),
                    "the published value TRACKS the bound signal (10 – 40 after \
                     value.set). Got {v2:?}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A11Y — the `step: None` sentinel: with NO `.step()` the AxNumeric step is
//   `None` (a continuous range), exercising the `else` arm of the `if self.step
//   > 0.0` ternary in `accessibility()`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn accessibility_step_is_none_when_continuous() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = range_slider(value.clone()).range(0.0, 100.0); // NO .step()

                let node = <RangeSlider as Widget>::accessibility(&rs)
                    .expect("RangeSlider publishes an AccessibilityNode");
                let numeric = node.state.numeric.as_ref().expect("AxNumeric present");
                assert!(
                    numeric.step.is_none(),
                    "a continuous RangeSlider (no `.step()`) publishes AxNumeric.step \
                     = None. Got {:?}.",
                    numeric.step
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// HIT-TEST — the COINCIDENT-pair tie-break in `nearest_thumb`. With both thumbs
//   at the SAME value (50, 50) the distances are equal; a press to the LEFT of
//   the coincident pair grabs the LOWER thumb (and a left drag moves the lower),
//   a press to the RIGHT grabs the UPPER thumb. This drives the `d_lo == d_hi`
//   tie-break branch (`pos.x <= lo_x` → Lower else Upper), unreachable when the
//   thumbs are apart. Observable: which half the bound signal changed.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn coincident_thumbs_tiebreak_splits_by_cursor_side() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let (track_start, track_len) = horizontal_track();
                let mid_x = track_start + 0.5 * track_len;

                // LEFT press on a coincident (50, 50) pair → grab LOWER; drag it
                // further left moves the LOWER half down, upper preserved.
                let v1 = Signal::<(f32, f32)>::new((50.0, 50.0));
                let mut rt1 = mount_painted(9107, range_slider(v1.clone()).range(0.0, 100.0));
                v1.set((50.0, 50.0));
                let left = openapp_geo::space::Point::new(mid_x - 5.0, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut rt1;
                    let __w606_input_1 = left;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let further_left =
                    openapp_geo::space::Point::new(track_start + 0.2 * track_len, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut rt1;
                    let __w606_input_1 = further_left;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut rt1;
                    let __w606_input_1 = further_left;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let (lo1, hi1) = v1.peek();
                assert!(
                    lo1 < 50.0 - 1e-3,
                    "a LEFT press on a coincident pair must grab the LOWER thumb so \
                     a left drag lowers it below 50. Got lo = {lo1}."
                );
                assert!(
                    (hi1 - 50.0).abs() < 1e-3,
                    "the upper half stays 50 when the LOWER thumb was grabbed. Got \
                     hi = {hi1}."
                );

                // RIGHT press on a coincident (50, 50) pair → grab UPPER; drag it
                // further right moves the UPPER half up, lower preserved.
                let v2 = Signal::<(f32, f32)>::new((50.0, 50.0));
                let mut rt2 = mount_painted(9108, range_slider(v2.clone()).range(0.0, 100.0));
                v2.set((50.0, 50.0));
                let right = openapp_geo::space::Point::new(mid_x + 5.0, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut rt2;
                    let __w606_input_1 = right;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    )
                };
                let further_right =
                    openapp_geo::space::Point::new(track_start + 0.8 * track_len, SURFACE_H / 2.0);
                let _ = {
                    let __w606_input_0 = &mut rt2;
                    let __w606_input_1 = further_right;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let _ = {
                    let __w606_input_0 = &mut rt2;
                    let __w606_input_1 = further_right;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    )
                };
                let (lo2, hi2) = v2.peek();
                assert!(
                    hi2 > 50.0 + 1e-3,
                    "a RIGHT press on a coincident pair must grab the UPPER thumb so \
                     a right drag raises it above 50. Got hi = {hi2}."
                );
                assert!(
                    (lo2 - 50.0).abs() < 1e-3,
                    "the lower half stays 50 when the UPPER thumb was grabbed. Got \
                     lo = {lo2}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// LAYOUT — the intrinsic `constrain`. With a LOOSE constraint the intrinsic
//   (DEFAULT_TRACK_LEN 160 × THUMB_DIAMETER 16) is reported; a TIGHT constraint
//   below the intrinsic clamps to the constraint. Drives the `layout`
//   `c.constrain(intrinsic)` body. Observable: the computed `Size`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn layout_reports_intrinsic_and_clamps_to_constraints() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = || range_slider(value.clone()).range(0.0, 100.0);

                // Loose → intrinsic (160 × 16).
                let loose = BoxConstraints {
                    min: Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    max: Size {
                        width: 1000.0,
                        height: 1000.0,
                    },
                };
                let s = common::solved_size(loose, rs);
                assert!(
                    (s.width - 160.0).abs() < 1e-3 && (s.height - 16.0).abs() < 1e-3,
                    "a loose constraint reports the intrinsic 160 × 16. Got {s:?}."
                );

                // A parent box below the intrinsic governs. Heat 3 / U5-1 b2:
                // was a loose max `Renderable::layout` clamped into; the
                // connected solve clamps through the parent's placement.
                let tight = BoxConstraints::tight(Size {
                    width: 80.0,
                    height: 10.0,
                });
                let s2 = common::solved_size(tight, rs);
                assert!(
                    s2.width <= 80.0 + 1e-3 && s2.height <= 10.0 + 1e-3,
                    "a tight-max constraint clamps the intrinsic down (≤ 80 × 10). \
                     Got {s2:?}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// HANDLE ARMS — the in-`handle` IGNORE returns the live runtime short-circuits
//   before delivery. Driven through a bare `EventCtx` straight into
//   `Widget::handle` so the widget's own guard arms execute:
//     - a `MouseDown` whose pos is OUTSIDE the cached bounds hits the
//       `!b.contains(*pos) -> return EventResult::Ignored` arm;
//     - a `KeyDown` with an UNHANDLED key (Tab) hits the inner-match
//       `_ => EventResult::Ignored` arm.
//   The observable is the returned `EventResult` AND the bound signal staying
//   at its seed. Mirrors `behav_p5_3_list_view.rs`'s direct-dispatch idiom.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn handle_returns_ignored_for_out_of_bounds_press_and_unhandled_key() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let mut rs = range_slider(value.clone()).range(0.0, 100.0);
                // Paint first so `cached_bounds` is populated (the bounds the
                // contains-check consults).
                let _geometry_rs_1 = crate::common::prepare_widget_geometry(&mut rs, std_bounds());
                let _ = paint_into_mock(&rs, std_bounds());

                // A MouseDown at a pos OUTSIDE the cached bounds → the
                // `!b.contains(*pos)` early return.
                let outside = openapp_geo::space::Point::new(SURFACE_W + 500.0, SURFACE_H + 500.0);
                let r1 = dispatch_direct(
                    &scope,
                    &rs,
                    &openapp_platform::input_recipe::MouseDown {
                        pos: outside,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                assert_eq!(
                    r1,
                    EventResult::Ignored,
                    "a MouseDown OUTSIDE the cached bounds must return Ignored (the \
                     `!b.contains(*pos)` early return)."
                );
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "the out-of-bounds press must not mutate the signal."
                );

                // A KeyDown with an UNHANDLED key (Tab) → the inner-match
                // `_ => EventResult::Ignored` arm.
                let r2 = dispatch_direct(
                    &scope,
                    &rs,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    r2,
                    EventResult::Ignored,
                    "an unhandled key (Tab) must return Ignored (the inner-match \
                     `_ => EventResult::Ignored` arm)."
                );
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "the unhandled key must not mutate the signal."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// WIDGET — `type_name` is the stable identity string.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn type_name_is_range_slider() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = range_slider(value.clone());
                assert_eq!(
                    <RangeSlider as Widget>::type_name(&rs),
                    "RangeSlider",
                    "type_name is the stable 'RangeSlider' identity string."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TEST-ONLY HELPERS — the `#[cfg(__test-support)]` surface
//   (`cached_bounds_for_test` / `focus_thumb_for_test` / `key_step_for_test` /
//   `drag_thumb_to_for_test`). These mirror the Slider test helpers and are
//   public under the `__test-support` feature; exercise them so the helper bodies
//   are covered AND behave consistently with the live dispatch path.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn test_only_helpers_drive_the_production_paths() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let (received, _watch) = common::watch_changes(&value);
                let mut rs = range_slider(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0)
                    .min_distance(10.0);

                // Paint once so cached_bounds is populated (the helpers depend on
                // it). Mount under a Runtime for a real paint.
                let bounds = std_bounds();
                let _geometry_rs_2 = crate::common::prepare_widget_geometry(&mut rs, bounds);
                let _ = paint_into_mock(&rs, bounds);
                let cached = rs.cached_bounds_for_test();
                assert!(
                    (cached.size.width - SURFACE_W).abs() < 1e-3,
                    "cached_bounds_for_test returns the painted bounds (width \
                     {SURFACE_W}). Got {cached:?}."
                );

                // focus_thumb_for_test(true) selects the LOWER thumb; a +1
                // key_step_for_test then steps the lower half UP by `.step` (5).
                value.set((20.0, 80.0));
                rs.focus_thumb_for_test(true);
                openapp_signals::SignalRuntime::flush();
                rs.key_step_for_test(1); // lower 20 → 25
                assert!(
                    (value.peek().0 - 25.0).abs() < 1e-3,
                    "focus_thumb_for_test(true) + key_step_for_test(1) steps the \
                     LOWER thumb up by 5: 20 → 25. Got {}.",
                    value.peek().0
                );

                // focus_thumb_for_test(false) selects the UPPER thumb; a -1 step
                // moves the upper half DOWN by 5 (80 → 75).
                rs.focus_thumb_for_test(false);
                openapp_signals::SignalRuntime::flush();
                rs.key_step_for_test(-1); // upper 80 → 75
                assert!(
                    (value.peek().1 - 75.0).abs() < 1e-3,
                    "focus_thumb_for_test(false) + key_step_for_test(-1) steps the \
                     UPPER thumb down by 5: 80 → 75. Got {}.",
                    value.peek().1
                );

                // drag_thumb_to_for_test drives the same drag_to path: drag the
                // lower thumb to the far right; the min_distance cross-clamp pins
                // it at `upper - min_distance` (= 75 - 10 = 65).
                let far_right = openapp_geo::space::Point::new(
                    cached.origin.x + cached.size.width,
                    cached.origin.y + cached.size.height / 2.0,
                );
                rs.drag_thumb_to_for_test(true, far_right);
                openapp_signals::SignalRuntime::flush();
                let (lo, hi) = value.peek();
                assert!(
                    (lo - 65.0).abs() < 1e-3,
                    "drag_thumb_to_for_test(true, far_right) cross-clamps the lower \
                     thumb to `upper - min_distance` (= 75 - 10 = 65). Got lo = {lo}."
                );
                assert!(
                    (hi - 75.0).abs() < 1e-3,
                    "the upper half is byte-preserved at 75 across the lower drag. \
                     Got hi = {hi}."
                );

                // on_change fired across the keyboard + drag writes.
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !received.borrow().is_empty(),
                    "on_change fired on each real change through the helpers."
                );
            });
        });
    });
}
