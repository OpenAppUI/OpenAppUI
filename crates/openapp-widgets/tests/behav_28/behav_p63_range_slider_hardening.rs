//! Phase 6.3 **range-slider HARDENING** regression witnesses (rs-01 / rs-03 /
//! rs-04). Band-aid-immune behavioral assertions over the SELF-MANAGING
//! prod-mount path (`insert_dyn` / `set_root` / `layout` / `paint` /
//! `dispatch_event` — NO `finalize()`, NO reactive node), mirroring
//! `behav_p63_range_slider_two_thumb.rs` and `slider_behavior.rs`.
//!
//! Each test asserts REAL widget state — the bound `Signal<(f32, f32)>` read
//! back via `peek()`, or the recorded `MockPainter` op-stream — NOT a return
//! value / trace / `NextWake` proxy (AP#15). Each FAILS before its fix and
//! PASSES after (verified RED→GREEN by neutering the fix):
//!
//!   - **rs-01** (keyboard): the `RangeSlider` is `is_focusable()` but had NO
//!     `KeyDown` arm, so a focused control was keyboard-inert. After the fix
//!     `ArrowRight`/`ArrowLeft` step the focused thumb, `ArrowUp`/`ArrowDown`
//!     select which thumb, and `Home`/`End` jump it — all routed through the
//!     same cross-clamp+recompose+`value.set` path the drag uses, so the
//!     `lo <= hi` and `min_distance` invariants hold for keyboard edits.
//!     Reverting the `KeyDown` arm re-REDs (the signal stays at its seed).
//!   - **rs-03** (finiteness): `range(NaN, 100)` used to make `self.max = NaN`,
//!     poisoning `fraction_of`'s `span = max - min` and painting NaN
//!     thumb-center / between-fill coordinates. After the finiteness-SSOT guard
//!     a non-finite bound falls back to the default `0.0..=1.0` domain so every
//!     recorded paint coordinate is finite. Reverting the guard re-REDs (the
//!     between-fill rect origin/width are NaN).
//!   - **rs-04** (degenerate seed): an inverted `(80, 20)` seed used to paint
//!     the LOWER thumb to the RIGHT of the upper with a zero-width between-fill,
//!     and an out-of-domain `hi` was never normalized by a drag. After the
//!     read-boundary `ordered_clamped` normalization the between-fill width is
//!     non-negative (frac_lo <= frac_hi) and a drag converges the tuple into an
//!     ordered, in-domain state. Reverting the normalization re-REDs.

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{range_slider, RangeSlider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;

/// Prime the process-global accessibility-prefs signal in a deliberately-leaked
/// scope so `RangeSlider::paint`'s `signal().get()` read never panics —
/// mirrors `behav_p63_range_slider_two_thumb.rs`'s helper.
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
/// self-managing prod-mount path (NO `finalize()`), mirroring
/// `behav_p63_range_slider_two_thumb.rs::mount_painted`.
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
    const TRACK_PAD: f32 = 8.0;
    (TRACK_PAD, SURFACE_W - 2.0 * TRACK_PAD)
}

// ─────────────────────────────────────────────────────────────────────────
// rs-01 — KEYBOARD adjustment over the LIVE dispatch path. A focused
//   RangeSlider receives KeyDown; ArrowDown selects the LOWER thumb, ArrowRight
//   steps it UP by `.step`, ArrowLeft steps it back, and the un-stepped UPPER
//   half is byte-preserved. AP#18: reverting the KeyDown arm leaves the signal
//   at its seed and every assert RE-REDs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rs01_keyboard_arrows_step_focused_thumb_and_preserve_other_half() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let (received, _watch) = common::watch_changes(&value);
                let rs = range_slider(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0)
                    .min_distance(10.0);

                let mut runtime = mount_painted(9001, rs);

                // Focus via a center click. The center (frac 0.5) is between the
                // two thumbs; we then explicitly select the LOWER thumb with
                // ArrowDown so the arrow steps are deterministic regardless of
                // which thumb the press grabbed.
                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };

                // Re-seed AFTER the focusing click (the press may have nudged a
                // thumb) so the step math is from a known (20, 80) base.
                value.set((20.0, 80.0));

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
                }; // select LOWER thumb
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
                }; // step lower UP by 5 → 25

                let (lo, hi) = value.peek();
                assert!(
                    (lo - 25.0).abs() < 1e-3,
                    "rs-01: ArrowRight on the focused (LOWER) thumb must step it UP by \
                     `.step` (5): 20 → 25. value.peek().0 = {lo}. If unchanged, the \
                     KeyDown arm did not write the signal (the rs-01 keyboard-inert bug)."
                );
                assert!(
                    (hi - 80.0).abs() < 1e-3,
                    "rs-01: stepping the LOWER thumb must PRESERVE the upper half \
                     byte-for-byte (80.0). value.peek().1 = {hi}."
                );

                // ArrowLeft steps the lower thumb back DOWN by 5 → 20.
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
                };
                assert!(
                    (value.peek().0 - 20.0).abs() < 1e-3,
                    "rs-01: ArrowLeft steps the focused LOWER thumb DOWN by `.step` \
                     (5): 25 → 20. Got {}.",
                    value.peek().0
                );

                // on_change fired for the keyboard writes (post-quantize).
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !received.borrow().is_empty(),
                    "rs-01: on_change must fire on each keyboard write."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// rs-01 — UPPER-thumb selection + Home/End jumps, with the min_distance
//   cross-clamp honored. ArrowUp selects the upper thumb; End jumps it to max;
//   Home jumps it down but is cross-clamped to `lower + min_distance` so it
//   never crosses. The lower half is byte-preserved by the upper-thumb edits.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rs01_keyboard_home_end_jumps_focused_thumb_respecting_cross_clamp() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = range_slider(value.clone())
                    .range(0.0, 100.0)
                    .min_distance(10.0);
                let mut runtime = mount_painted(9002, rs);

                let center = openapp_geo::space::Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = center;
                    let runtime: &mut Runtime = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                value.set((20.0, 80.0));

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
                }; // select UPPER thumb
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
                }; // upper → max (100)
                let (lo1, hi1) = value.peek();
                assert!(
                    (hi1 - 100.0).abs() < 1e-3,
                    "rs-01: End jumps the focused UPPER thumb to max (100). Got {hi1}."
                );
                assert!(
                    (lo1 - 20.0).abs() < 1e-3,
                    "rs-01: an UPPER-thumb End must PRESERVE the lower half (20). Got {lo1}."
                );

                // Home would drive the upper thumb to min (0), but the
                // min_distance cross-clamp pins it at `lower + min_distance`
                // = 20 + 10 = 30, never crossing the lower thumb.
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
                let (lo2, hi2) = value.peek();
                assert!(
                    (hi2 - 30.0).abs() < 1e-3,
                    "rs-01: Home on the UPPER thumb is cross-clamped to \
                     `lower + min_distance` (= 20 + 10 = 30), never crossing the lower. \
                     value.peek().1 = {hi2}."
                );
                assert!(
                    (lo2 - 20.0).abs() < 1e-3,
                    "rs-01: the lower half stays byte-preserved (20) across the upper \
                     thumb's Home. Got {lo2}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// rs-03 — FINITENESS. `range(NaN, 100)` (and `range(0, +Inf)`) must NOT paint
//   non-finite geometry. With the finiteness-SSOT fallback the domain reverts
//   to the default `0.0..=1.0`, so every recorded between-fill `fill_rrect`
//   coordinate is finite. AP#18: reverting the `is_finite` guard makes
//   `self.max = NaN` and the between-fill rect origin.x / width NaN.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rs03_nonfinite_range_paints_only_finite_geometry() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                for (label, min, max) in [
                    ("NaN min", f32::NAN, 100.0_f32),
                    ("NaN max", 0.0_f32, f32::NAN),
                    ("+Inf max", 0.0_f32, f32::INFINITY),
                    ("-Inf min", f32::NEG_INFINITY, 100.0_f32),
                ] {
                    let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                    let mut rs = range_slider(value.clone()).range(min, max);
                    let _geometry_rs_0 = crate::common::prepare_widget_geometry(&mut rs, bounds);
                    let mock = paint_into_mock(&rs, bounds);

                    // EVERY recorded rect fill (the unfilled track + the accent
                    // between-fill) must have finite geometry. Before the
                    // finiteness guard, a NaN bound makes the between-fill
                    // origin.x / width NaN.
                    let mut saw_fill = false;
                    for (r, _) in mock.rect_fill_calls() {
                        saw_fill = true;
                        assert!(
                            r.origin.x.is_finite()
                                && r.origin.y.is_finite()
                                && r.size.width.is_finite()
                                && r.size.height.is_finite(),
                            "rs-03 ({label}): range({min}, {max}) painted a NON-FINITE rect \
                             {r:?}. A non-finite bound must fall back to the default domain so \
                             no NaN/±Inf coordinate reaches the painter."
                        );
                    }
                    assert!(
                        saw_fill,
                        "rs-03 ({label}): the RangeSlider must still paint its track + \
                         between-fill (the finiteness fallback yields a valid 0..1 domain)."
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// rs-04 — DEGENERATE SEED (inverted). An inverted `(80, 20)` seed must NOT
//   paint the lower thumb to the RIGHT of the upper with a zero-width
//   between-fill. After the read-boundary `ordered_clamped` normalization the
//   between-fill spans `frac(20)..frac(80)` (a positive width, lower-left of
//   upper). AP#18: reverting the normalization re-REDs (no positive-width
//   between-fill at the ordered span).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rs04_inverted_seed_paints_ordered_nonnegative_between_fill() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((80.0, 20.0)); // INVERTED
                let mut rs = range_slider(value.clone()).range(0.0, 100.0);
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };
                let _geometry_rs_1 = crate::common::prepare_widget_geometry(&mut rs, bounds);
                let mock = paint_into_mock(&rs, bounds);

                // The ordered between-fill spans frac(20)=0.2 .. frac(80)=0.8.
                let (track_start, track_len) = horizontal_track();
                let expect_origin_x = track_start + 0.2 * track_len;
                let expect_width = (0.8 - 0.2) * track_len;

                let between = mock.rect_fill_calls().find(|(r, _)| {
                    (r.origin.x - expect_origin_x).abs() < 1.0
                        && (r.size.width - expect_width).abs() < 1.0
                });
                assert!(
                    between.is_some(),
                    "rs-04: an INVERTED seed (80, 20) must render an ORDERED between-fill \
                     spanning frac(20)=0.2..frac(80)=0.8 (origin.x ≈ {expect_origin_x:.2}, \
                     width ≈ {expect_width:.2}). Without normalization the fill collapses to \
                     ZERO width (frac_hi - frac_lo = 0.2 - 0.8 < 0). Recorded fills: {:?}",
                    mock.rect_fill_calls().map(|(r, _)| r).collect::<Vec<_>>()
                );

                // Every recorded between-fill has NON-NEGATIVE width (lower
                // thumb is never visually right of the upper).
                for (r, _) in mock.rect_fill_calls() {
                    assert!(
                        r.size.width >= -1e-3,
                        "rs-04: no recorded fill may have negative width (got {r:?})."
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// rs-04 — OUT-OF-DOMAIN seed normalized by a drag. Seed `(20, 80)` over a
//   `range(0, 50)` domain (hi=80 is ABOVE max). A LOWER-thumb drag must
//   converge the WHOLE tuple into the `[0, 50]` domain (the stale out-of-domain
//   `hi` is clamped to 50, not left at 80 forever). AP#18: reverting the
//   `ordered_clamped` reference-clamp in `write_thumb_raw` leaves `hi == 80`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rs04_out_of_domain_seed_converges_into_domain_on_drag() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let rs = range_slider(value.clone()).range(0.0, 50.0); // max = 50; hi=80 is out of domain
                let mut runtime = mount_painted(9004, rs);

                // Drag the LOWER thumb a little. The drag's cross-clamp reads the
                // ORDERED+CLAMPED reference tuple, so the recomposed tuple lands
                // in-domain and well-ordered.
                let (track_start, track_len) = horizontal_track();
                let press =
                    openapp_geo::space::Point::new(track_start + 0.1 * track_len, SURFACE_H / 2.0);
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
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: press,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                let (lo, hi) = value.peek();
                assert!(
                    (-1e-3..=50.0 + 1e-3).contains(&lo),
                    "rs-04: after a drag the lower half must be inside the domain [0, 50]. \
                     Got {lo}."
                );
                assert!(
                    hi <= 50.0 + 1e-3,
                    "rs-04: a drag must NORMALIZE the stale out-of-domain upper half down to \
                     the domain max (50), not leave it stuck at 80. value.peek().1 = {hi}."
                );
                assert!(
                    lo <= hi + 1e-3,
                    "rs-04: the recomposed tuple must be ORDERED (lo <= hi). Got ({lo}, {hi})."
                );
            });
        });
    });
}
