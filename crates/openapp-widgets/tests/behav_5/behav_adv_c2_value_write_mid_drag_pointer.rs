//! **Adversarial-conformance card J (cells J1/J2/J3) — bound-value external
//! write MID-DRAG on the POINTER-drag value controls: `Slider`, `Dial`,
//! `RangeSlider` × C2.**
//!
//! # The adversarial condition (C2 — mid-interaction state mutation)
//!
//! A live pointer drag owns a thumb (`Slider`), a rotary knob (`Dial`), or one
//! of two thumbs (`RangeSlider`). WHILE the drag is in flight — after the
//! `MouseDown` grab, before the `MouseUp` release — some OTHER code writes the
//! caller-owned bound `Signal` from outside (a two-way binding echo, a model
//! sync, an animation). Then the drag CONTINUES (`MouseMove`). Whose value
//! wins, and do the widget's numeric invariants survive the collision?
//!
//! # Oracle (NO_SPEC → most-defensible coherent doctrine)
//!
//! `docs/WIDGETS.md` §8 / §A.1.10 and the widget rustdoc document the value
//! signal as the single source of truth and the drag as a PURE function of the
//! POINTER position (`Slider::drag_to` maps `pos → clamp_quantize → set`;
//! `Dial::angular_value_at`; `RangeSlider::raw_value_at`). None documents the
//! external-write-mid-drag collision, so the post-condition is the MOST
//! DEFENSIBLE coherent behavior these documented mechanisms compose to:
//!
//!   * **Drag authority.** An ABSOLUTE-position pointer drag re-derives the
//!     dragged component's value from the CURRENT pointer on every `MouseMove`,
//!     ignoring the current signal value. So the next `MouseMove` after an
//!     external write OVERWRITES that write for the dragged component — the
//!     drag retains authority over the thumb it owns. (Contrast the RELATIVE
//!     wheel control `TimePicker`, whose file-B sibling documents the opposite:
//!     a wheel tick advances FROM the externally-written value.)
//!   * **Non-dragged component honored.** For the two-component `RangeSlider`,
//!     `write_thumb_raw` reads the CURRENT tuple and preserves the UN-dragged
//!     half — so an external write to the OTHER thumb PERSISTS through the drag,
//!     and the dragged thumb cross-clamps against the externally-written other
//!     half.
//!   * **Invariants hold at settle.** `value ∈ [min, max]`, `value` on a `step`
//!     multiple, and (RangeSlider) `lo <= hi` + `hi - lo >= min_distance` hold
//!     after the collision, because every write routes through
//!     `clamp_quantize` / the cross-clamp regardless of the intervening
//!     external write.
//!
//! The observables are the bound-signal `peek()` (the SSOT the paint is a pure
//! function of), the `on_change` handler spy (a real payload buffer), and the
//! MockPainter FILLED-TRACK geometry (`fill_rrect` width = `frac * track_len`,
//! captured verbatim). Band-aid-immune: a widget that let the external write
//! win, that clobbered the other half, or that dropped an invariant fails a
//! value/geometry assertion, not a no-panic check.
//!
//! FRAMEDUMPS (owner-mandated visual evidence for a drag-visual card) for the
//! representative `Slider` cell land in
//! `scratchpad/adversarial_framedumps/J/` at rest / mid-drag-under-external-write
//! / settled — the mid-drag frame is the money shot: the thumb tracks the
//! POINTER, not the external write.
//!
//! DO NOT weaken or `#[ignore]` — a red here is the deliverable.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::AccessibilityPreferences;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, WidgetApp};
use openapp_widgets::{Dial, RangeSlider, Slider};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// ── Geometry shared by the direct-dispatch cells. A wide, short surface that
//    comfortably fits a horizontal Slider / RangeSlider track; the Dial gets a
//    square surface of its own (`DIAL_SURFACE`). ──
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;
const TRACK_PAD: f32 = 8.0; // == Slider/RangeSlider THUMB_DIAMETER * 0.5
const DIAL_SURFACE: f32 = 96.0;

fn wide_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

fn dial_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: DIAL_SURFACE,
            height: DIAL_SURFACE,
        },
    }
}

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle never
/// drops (mirrors `slider_behavior.rs`). Every widget `paint()` in this file
/// reads it, so it must outlive the per-test scope on the shared worker thread.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Dispatch `event` straight through `w.handle(..)` on a real `EventCtx` inside
/// the live scope — the self-managed prod path (the widget owns its own
/// `is_dragging`/`active_thumb` Cell across successive calls). Mirrors
/// `behav_p63_time_picker_hour_increment.rs::dispatch`.
fn dispatch(
    scope: &SignalScope,
    w: &dyn openapp_widget::Widget,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        w.handle(&mut ctx, event)
    })
}

/// True iff `v` is (within float tolerance) a multiple of `step` measured from
/// `origin`. Pins the quantization invariant.
fn is_step_multiple(v: f32, origin: f32, step: f32) -> bool {
    if step <= 0.0 {
        return true;
    }
    let n = ((v - origin) / step).round();
    ((origin + n * step) - v).abs() < 1e-3
}

/// The widths of the horizontal filled/track `fill_rrect`s the Slider/RangeSlider
/// paints along the track centerline (height == 4.0 == TRACK_THICKNESS). The
/// FILLED portion's width is `frac * track_len`, so it is a band-aid-immune
/// witness of WHICH value reached the visual.
fn track_rrect_widths(mock: &MockPainter) -> Vec<f32> {
    mock.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| (r.size.height - 4.0).abs() < 0.5)
        .map(|r| r.size.width)
        .collect()
}

// ═══════════════════════════════════════════════════════════════════════════
// J1 — Slider × C2. A linear thumb drag jumps to the pressed position, then an
// external `value.set` lands mid-drag; the next MouseMove re-maps the pointer
// and MUST overwrite the external write (drag authority), landing in-range on a
// step multiple.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn slider_drag_keeps_authority_over_external_write() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Domain 0..100, step 5, seed 50.
                let value = Signal::<f32>::new(50.0);
                let (received, _watch) = common::watch_changes(&value);
                let mut slider = Slider::new(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0);

                // Paint once to cache the track bounds the drag maps against.
                let _geometry_slider_0 = crate::common::prepare_widget_geometry(&mut slider, wide_bounds());
                let _ = paint_into_mock(&slider, wide_bounds());

                // Grab the thumb near the RIGHT edge → jumps to ~max.
                let press = openapp_geo::space::Point::new (
                     TRACK_PAD + (SURFACE_W - 2.0 * TRACK_PAD) * 0.98,
                     SURFACE_H * 0.5,
                );
                assert_eq!(dispatch(&scope, &slider, &openapp_platform::input_recipe::MouseDown::new(press).build()), EventResult::Handled);
                let after_press = value.peek();
                assert!(
                    after_press >= 90.0 && is_step_multiple(after_press, 0.0, 5.0),
                    "J1 — the press near the right edge grabs the thumb near max on a \
                     step multiple. Got {after_press}."
                );

                // ADVERSITY — an external write lands MID-DRAG (an out-of-step,
                // far-from-pointer value the drag must not honor).
                value.set(5.0);
                assert_eq!(value.peek(), 5.0, "the external write lands while the drag is owned");

                // CONTINUE the drag to mid-track → the pointer maps to ~50.
                let mid = openapp_geo::space::Point::new (
                     TRACK_PAD + (SURFACE_W - 2.0 * TRACK_PAD) * 0.5,
                     SURFACE_H * 0.5,
                );
                assert_eq!(dispatch(&scope, &slider, &openapp_platform::input_recipe::MouseMove::new(mid).build()), EventResult::Handled);
                let after_move = value.peek();

                // DRAG AUTHORITY: the dragged value tracks the POINTER (~50),
                // NOT the external write (5).
                assert!(
                    (after_move - 50.0).abs() < 1e-3,
                    "J1 (drag authority) — after an external write=5 mid-drag, the next \
                     MouseMove to mid-track must re-assert the POINTER value (50), \
                     overwriting the external write. Got {after_move}."
                );
                assert_ne!(
                    after_move, 5.0,
                    "J1 — the external mid-drag write must NOT survive the continued drag \
                     (the drag owns the thumb)."
                );

                // INVARIANTS at settle: in-range + step multiple.
                assert!(
                    (0.0..=100.0).contains(&after_move) && is_step_multiple(after_move, 0.0, 5.0),
                    "J1 — the settled value stays in [0,100] on a step-5 multiple. Got {after_move}."
                );

                // Geometry cross-check: the FILLED-track rrect width reflects the
                // POINTER fraction (~0.5 * 224 = 112), never the external
                // fraction (~0.05 * 224 = 11.2).
                _geometry_slider_0.set(Some(wide_bounds()));
                crate::common::refresh_widget_geometry(&slider, wide_bounds());
                let mock = paint_into_mock(&slider, wide_bounds());
                let widths = track_rrect_widths(&mock);
                let track_len = SURFACE_W - 2.0 * TRACK_PAD; // 224
                assert!(
                    widths.iter().any(|w| (w - 0.5 * track_len).abs() < 2.0),
                    "J1 (paint) — a filled-track rrect must be drawn at the POINTER \
                     fraction (~{}). Widths seen: {widths:?}.",
                    0.5 * track_len
                );
                assert!(
                    !widths.iter().any(|w| (w - 0.05 * track_len).abs() < 2.0),
                    "J1 (paint) — NO filled-track rrect may reflect the external write \
                     fraction (~{}). Widths seen: {widths:?}.",
                    0.05 * track_len
                );

                let _ = dispatch(&scope, &slider, &openapp_platform::input_recipe::MouseUp::new(mid).build());
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    *received.borrow().last().unwrap(),
                    after_move,
                    "J1 — on_change last-fired with the pointer-authoritative value."
                );
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// J2 — Dial × C2. A rotary drag maps the pointer ANGLE about the knob center.
// An external write lands mid-drag; the next MouseMove re-maps the pointer angle
// and MUST overwrite the external write (drag authority), landing in-range on a
// step multiple.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn dial_rotary_drag_keeps_authority_over_external_write() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Domain 0..100, step 5, seed 0.
                let value = Signal::<f32>::new(0.0);
                let (received, _watch) = common::watch_changes(&value);
                let mut dial = Dial::new(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0);

                let _geometry_dial_1 = crate::common::prepare_widget_geometry(&mut dial, dial_bounds());
                let _ = paint_into_mock(&dial, dial_bounds());
                let center = openapp_geo::space::Point::<openapp_geo::space::Committed>::new (
                     DIAL_SURFACE * 0.5,
                     DIAL_SURFACE * 0.5,
                );
                // The gap-bottom sweep (135°..405°): straight UP from center
                // (12 o'clock) is the mid-sweep → value ~50.
                let top = openapp_geo::space::Point::new (
                     center.x,
                     center.y - DIAL_SURFACE * 0.25,
                );
                assert_eq!(dispatch(&scope, &dial, &openapp_platform::input_recipe::MouseDown::new(top).build()), EventResult::Handled);
                let after_press = value.peek();
                assert!(
                    (after_press - 50.0).abs() < 6.0 && is_step_multiple(after_press, 0.0, 5.0),
                    "J2 — a press at 12-o'clock maps to the mid-sweep (~50) on a step \
                     multiple. Got {after_press}."
                );

                // ADVERSITY — external write mid-drag.
                value.set(7.0);
                assert_eq!(value.peek(), 7.0);

                // CONTINUE the drag to the lower-RIGHT sweep end → value ~max.
                let lower_right = openapp_geo::space::Point::new (
                     center.x + DIAL_SURFACE * 0.18,
                     center.y + DIAL_SURFACE * 0.18,
                );
                assert_eq!(
                    dispatch(&scope, &dial, &openapp_platform::input_recipe::MouseMove::new(lower_right).build()),
                    EventResult::Handled
                );
                let after_move = value.peek();

                // DRAG AUTHORITY: the value tracks the POINTER angle (near max),
                // NOT the external write (7).
                assert!(
                    after_move >= 90.0,
                    "J2 (drag authority) — after an external write=7 mid-drag, the next \
                     MouseMove to the sweep-end must re-assert the POINTER angle (near \
                     max), overwriting the external write. Got {after_move}."
                );
                assert_ne!(after_move, 7.0, "J2 — the external mid-drag write must not survive.");
                assert!(
                    (0.0..=100.0).contains(&after_move) && is_step_multiple(after_move, 0.0, 5.0),
                    "J2 — the settled value stays in [0,100] on a step-5 multiple. Got {after_move}."
                );

                // The painted indicator is a pure function of value.get(): its
                // computed center for the pointer value differs from the external
                // value's center (the position reached the visual, not the write).
                let c_pointer = dial.indicator_center_for_test(after_move);
                let c_external = dial.indicator_center_for_test(7.0);
                let d = ((c_pointer.x - c_external.x).powi(2) + (c_pointer.y - c_external.y).powi(2))
                    .sqrt();
                assert!(
                    d > 5.0,
                    "J2 (paint) — the indicator center for the pointer value must differ \
                     from the external write's center (the drag position reached the \
                     visual). Separation {d}."
                );

                let _ = dispatch(&scope, &dial, &openapp_platform::input_recipe::MouseUp::new(lower_right).build());
                openapp_signals::SignalRuntime::flush();
                assert_eq!(*received.borrow().last().unwrap(), after_move);
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// J3 — RangeSlider × C2. A lower-thumb drag is in flight; an external write
// moves BOTH halves of the tuple. The next MouseMove must (a) re-assert the
// POINTER value for the DRAGGED (lower) thumb, (b) HONOR the external write to
// the UN-dragged (upper) half, and (c) hold `lo <= hi` + `min_distance`.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn range_slider_drag_authority_and_external_other_half_honored() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Domain 0..100, step 5, min_distance 10, seed (20, 80).
                let value = Signal::<(f32, f32)>::new((20.0, 80.0));
                let (received, _watch) = common::watch_changes(&value);
                let mut rs = RangeSlider::new(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0)
                    .min_distance(10.0);

                let _geometry_rs_2 = crate::common::prepare_widget_geometry(&mut rs, wide_bounds());
                let _ = paint_into_mock(&rs, wide_bounds());
                let track_len = SURFACE_W - 2.0 * TRACK_PAD; // 224
                let at = |frac: f32| openapp_geo::space::Point::new (
                     TRACK_PAD + frac * track_len,
                     SURFACE_H * 0.5,
                );

                // Grab NEAR the lower thumb (frac 0.2) — press slightly right of
                // it (frac 0.3) so `nearest_thumb` picks Lower and jumps it to 30.
                assert_eq!(dispatch(&scope, &rs, &openapp_platform::input_recipe::MouseDown::new(at(0.30)).build()), EventResult::Handled);
                let (lo0, hi0) = value.peek();
                assert!(
                    (lo0 - 30.0).abs() < 1e-3 && (hi0 - 80.0).abs() < 1e-3,
                    "J3 — the press grabs the LOWER thumb and jumps it to 30, upper \
                     untouched at 80. Got ({lo0}, {hi0})."
                );

                // ADVERSITY — an external write moves BOTH halves mid-drag:
                // lower→10 (far from the pointer that follows), upper→55.
                value.set((10.0, 55.0));
                assert_eq!(value.peek(), (10.0, 55.0));

                // CONTINUE the lower-thumb drag → pointer maps the LOWER half to 40.
                assert_eq!(dispatch(&scope, &rs, &openapp_platform::input_recipe::MouseMove::new(at(0.40)).build()), EventResult::Handled);
                let (lo, hi) = value.peek();

                // (a) DRAG AUTHORITY over the dragged (lower) thumb: it tracks
                //     the POINTER (40), NOT the external low (10).
                assert!(
                    (lo - 40.0).abs() < 1e-3,
                    "J3 (drag authority) — the dragged LOWER thumb re-asserts the POINTER \
                     value (40) over the external write (10). Got lo={lo}."
                );
                // (b) The UN-dragged (upper) half HONORS the external write (55),
                //     NOT the original seed (80).
                assert!(
                    (hi - 55.0).abs() < 1e-3,
                    "J3 (other half honored) — the un-dragged UPPER half preserves the \
                     EXTERNAL mid-drag write (55), not the seed (80). Got hi={hi}."
                );
                // (c) Invariants: ordered, in-domain, step multiples, and the
                //     dragged thumb cross-clamped against the externally-written
                //     upper by min_distance (55 - 40 = 15 >= 10).
                assert!(lo <= hi, "J3 — ordering lo<=hi holds. Got ({lo}, {hi}).");
                assert!(
                    hi - lo >= 10.0 - 1e-3,
                    "J3 — min_distance (10) holds against the externally-written upper. \
                     Got gap {}.",
                    hi - lo
                );
                assert!(
                    (0.0..=100.0).contains(&lo)
                        && (0.0..=100.0).contains(&hi)
                        && is_step_multiple(lo, 0.0, 5.0)
                        && is_step_multiple(hi, 0.0, 5.0),
                    "J3 — both halves stay in [0,100] on step-5 multiples. Got ({lo}, {hi})."
                );

                // Cross-clamp arm: drag the lower thumb UP INTO the externally-written
                // upper (55). It must PIN at hi - min_distance = 45, never crossing.
                assert_eq!(dispatch(&scope, &rs, &openapp_platform::input_recipe::MouseMove::new(at(0.90)).build()), EventResult::Handled);
                let (lo2, hi2) = value.peek();
                assert!(
                    (lo2 - 45.0).abs() < 1e-3 && (hi2 - 55.0).abs() < 1e-3,
                    "J3 (cross-clamp) — dragging the lower thumb past the externally-written \
                     upper pins it at hi - min_distance = 45; the two never cross. Got ({lo2}, {hi2})."
                );

                let _ = dispatch(&scope, &rs, &openapp_platform::input_recipe::MouseUp::new(at(0.90)).build());
                openapp_signals::SignalRuntime::flush();
                assert_eq!(*received.borrow().last().unwrap(), (lo2, hi2));
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// FRAMEDUMP (owner-mandated) — the representative Slider cell rendered through a
// live HeadlessHarness at rest / mid-drag-under-external-write / settled. The
// mid-drag frame is the evidence: the thumb tracks the pointer, not the write.
// ═══════════════════════════════════════════════════════════════════════════
fn framedump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/J")
}

#[test]
fn framedump_slider_drag_authority_over_external_write() {
    let (after_move, external, dir) = on_main(|| {
        let dir = framedump_dir();
        let value = Signal::<f32>::new(50.0);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle and hands each rebuild a fresh clone of the SAME cell, so the
        // mid-drag external write below still targets the slider's signal.
        let value_build = value.clone();
        let build =
            move || WidgetApp::root(Slider::new(value_build.clone()).range(0.0, 100.0).step(5.0));
        let app = WidgetApp::new(build);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 240.0,
                height: 40.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let root = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("rt")
            .root()
            .expect("root");
        let b = h.widget_bounds(root).expect("slider bounds");
        let pad = 8.0_f32;
        let track_len = b.size.width - 2.0 * pad;
        let y = b.origin.y + b.size.height * 0.5;
        let at = |frac: f32| openapp_geo::space::Point::new(b.origin.x + pad + frac * track_len, y);

        openapp_widgets_testkit::dump(
            &mut // (1) REST — thumb at seed (50, mid-track).
        h,
            "adversarial_framedumps/J/J_slider_1_rest",
        )
        .expect("scenario dump");

        // Grab near the right edge, then an external write lands mid-drag.
        h.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(at(0.98)).build());
        value.set(5.0); // external write to near-min while the drag is owned

        // Continue the drag to mid-track — pointer authority re-asserts ~50.
        h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(at(0.5)).build());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut // (2) MID-DRAG under the external write — the thumb sits at the POINTER
        //     (mid), NOT at the external write (near-left).
        h,
            "adversarial_framedumps/J/J_slider_2_mid_drag_external_write",
        )
        .expect("scenario dump");
        let after_move = value.peek();

        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(at(0.5)).build());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut // (3) SETTLED.
        h,
            "adversarial_framedumps/J/J_slider_3_settled",
        )
        .expect("scenario dump");

        (after_move, value.peek(), dir)
    });

    assert!(
        (after_move - 50.0).abs() < 1e-3,
        "framedump — the drag re-asserted the pointer value (50) over the external \
         write. Got {after_move} (signal now {external})."
    );
    let d: &Path = &framedump_dir();
    assert!(
        d.join("J_slider_2_mid_drag_external_write/frame.png")
            .exists(),
        "framedump — the mid-drag evidence PNG must be on disk."
    );
    eprintln!("card-J slider framedumps written to {}", dir.display());
}
