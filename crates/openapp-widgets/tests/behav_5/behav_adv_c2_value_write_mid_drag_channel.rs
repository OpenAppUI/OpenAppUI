//! **Adversarial-conformance card J (cells J4/J5) — bound-value external write
//! MID-INTERACTION on the CHANNEL-drag `ColorPicker` and the WHEEL-tick
//! `TimePicker` × C2.**
//!
//! # The adversarial condition (C2 — mid-interaction state mutation)
//!
//! File A pins the ABSOLUTE-position POINTER drags (Slider/Dial/RangeSlider).
//! This file covers the two value controls whose interaction shape differs:
//!
//!   * **`ColorPicker` — a per-channel field/strip drag.** An SV-field drag
//!     owns the `(saturation, value)` channels; hue + alpha are the NON-dragged
//!     channels the recompose PRESERVES from the current color. An external
//!     `Signal<Color>::set` lands mid-drag; the next `MouseMove` re-derives
//!     `(s, v)` from the pointer and threads the CURRENT (externally-written)
//!     hue + alpha through `Color::from_hsv`.
//!   * **`TimePicker` — a RELATIVE wheel-tick control.** Each `Scroll` tick
//!     reads the CURRENT value and advances the pointed segment by `±1` with a
//!     `rem_euclid` wrap — there is NO drag-ownership. An external
//!     `Signal<Time>::set` between ticks is naturally the base the next tick
//!     advances from.
//!
//! # Oracle (NO_SPEC → most-defensible coherent doctrine)
//!
//! No doc covers the external-write-mid-interaction collision, so the
//! post-condition is the most defensible behavior the DOCUMENTED mechanisms
//! (`docs/WIDGETS.md` §A.1.10; the `drag_sv` channel-preserving recompose; the
//! `apply_*_tick` `normalized()`-then-wrap) compose to:
//!
//!   * **`ColorPicker` (drag authority + non-dragged channels honored).** The
//!     DRAGGED channels `(s, v)` re-assert the POINTER over the external write;
//!     the NON-dragged channels (hue, alpha) HONOR the external write (they are
//!     read from the current color and preserved); every channel stays in
//!     `[0, 1]` / `[0, 360)`.
//!   * **`TimePicker` (relative authority + wrap invariant).** The next wheel
//!     tick advances FROM the externally-written value (NOT from the
//!     pre-adversity value) — the distinguishing contrast with the absolute
//!     pointer drags — and the `rem_euclid` wrap invariant holds at the segment
//!     boundary (hour `23 → 0`); the un-ticked segment reflects the external
//!     write.
//!
//! Observables are the bound-signal `peek()` (the SSOT the paint is a pure
//! function of) + the `on_change` handler spy. Band-aid-immune: a widget that
//! let the external write win the dragged channels, that clobbered the
//! preserved channels, that advanced the tick from the stale pre-adversity
//! value, or that dropped the wrap fails a value assertion, not a no-panic
//! check.
//!
//! FRAMEDUMPS for the representative `ColorPicker` cell land in
//! `scratchpad/adversarial_framedumps/J/` at rest / mid-drag-under-external-write
//! / settled.
//!
//! DO NOT weaken or `#[ignore]` — a red here is the deliverable.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::{Modifiers, ScrollPhase, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::AccessibilityPreferences;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, WidgetApp};
use openapp_widgets::{ColorPicker, Time, TimePicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const CP_W: f32 = 200.0;
const CP_H: f32 = 240.0;
const TP_W: f32 = 132.0;
const TP_H: f32 = 28.0;

fn cp_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: CP_W,
            height: CP_H,
        },
    }
}
fn tp_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: TP_W,
            height: TP_H,
        },
    }
}

fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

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

fn scroll_at<S>(pos: openapp_geo::space::Point<S>, dy: f32) -> UiEvent<S> {
    UiEvent::Scroll {
        pos,
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::NONE,
        phase: ScrollPhase::Moved,
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// J4 — ColorPicker × C2. An SV-field drag owns (saturation, value); an external
// color write lands mid-drag; the next MouseMove re-asserts (s, v) from the
// POINTER while HONORING the external hue + alpha (the preserved channels).
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn color_picker_sv_drag_authority_and_external_hue_alpha_honored() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Seed HSV(200, 0.7, 0.7, opaque).
                let seed = Color::from_hsv(200.0, 0.7, 0.7, 1.0);
                let color = Signal::new(seed);
                let (received, _watch) = common::watch_changes(&color);
                let mut picker = ColorPicker::new(color.clone());

                // Prepare the SV-field rect before painting or dragging.
                let _geometry_picker = common::prepare_widget_geometry(&mut picker, cp_bounds());
                let _ = paint_into_mock(&picker, cp_bounds());
                let owner = openapp_widget::GeometryBounds::default();
                owner.bind(_geometry_picker.read_only());
                let sv = picker.sv_rect_for_test();
                assert!(
                    sv.size.width > 1.0 && sv.size.height > 1.0,
                    "SV rect populated by geometry preparation"
                );
                // Map an (s, v) target to a window-local point inside sv_rect
                // (s grows L→R, v grows bottom→top).
                let sv_pt = |s: f32, v: f32| {
                    owner.to_committed(openapp_geo::space::Point::new(
                        sv.origin.x + s * sv.size.width,
                        sv.origin.y + (1.0 - v) * sv.size.height,
                    ))
                };

                // Grab the SV field at (s,v) = (0.3, 0.85) → begins the drag,
                // preserves hue(200) + alpha(1).
                assert_eq!(
                    dispatch(
                        &scope,
                        &picker,
                        &openapp_platform::input_recipe::MouseDown::new(sv_pt(0.3, 0.85)).build()
                    ),
                    EventResult::Handled
                );
                let after_press = color.peek();
                assert!(
                    (after_press.hue() - 200.0).abs() < 12.0,
                    "J4 — the SV press preserves hue (200). Got {}.",
                    after_press.hue()
                );

                // ADVERSITY — external color write mid-drag: hue→40, alpha→0.4,
                // and s→0.95 (far from the pointer target that follows).
                let external = Color::from_hsv(40.0, 0.95, 0.95, 0.4);
                color.set(external);

                // CONTINUE the SV drag to (s,v) = (0.4, 0.5).
                assert_eq!(
                    dispatch(
                        &scope,
                        &picker,
                        &openapp_platform::input_recipe::MouseMove::new(sv_pt(0.4, 0.5)).build()
                    ),
                    EventResult::Handled
                );
                let after = color.peek();

                // (a) DRAG AUTHORITY over the dragged channels: (s,v) track the
                //     POINTER (~0.4, ~0.5), NOT the external write (s≈0.95).
                assert!(
                    (after.saturation() - 0.4).abs() < 0.06,
                    "J4 (drag authority) — saturation re-asserts the POINTER (0.4) over the \
                     external write (0.95). Got {}.",
                    after.saturation()
                );
                assert!(
                    (after.value() - 0.5).abs() < 0.06,
                    "J4 (drag authority) — value re-asserts the POINTER (0.5). Got {}.",
                    after.value()
                );
                assert!(
                    (after.saturation() - 0.95).abs() > 0.1,
                    "J4 — the external saturation (0.95) must NOT survive the continued drag."
                );

                // (b) NON-dragged channels HONOR the external write: hue≈40 (not
                //     the seed 200), alpha≈0.4 (not the seed 1.0).
                assert!(
                    (after.hue() - 40.0).abs() < 12.0,
                    "J4 (channels honored) — the un-dragged HUE preserves the EXTERNAL write \
                     (40), not the seed (200). Got {}.",
                    after.hue()
                );
                assert!(
                    ((after.a() as f32 / 255.0) - 0.4).abs() < 0.02,
                    "J4 (channels honored) — the un-dragged ALPHA preserves the EXTERNAL write \
                     (0.4), not the seed (1.0). Got {}.",
                    after.a() as f32 / 255.0
                );

                // (c) Invariants: every channel in range.
                assert!(
                    (0.0..=1.0).contains(&after.saturation())
                        && (0.0..=1.0).contains(&after.value())
                        && (0.0..360.0).contains(&after.hue()),
                    "J4 — all channels in range. hsv=({}, {}, {}).",
                    after.hue(),
                    after.saturation(),
                    after.value()
                );

                let _ = dispatch(
                    &scope,
                    &picker,
                    &openapp_platform::input_recipe::MouseUp::new(sv_pt(0.4, 0.5)).build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    *received.borrow().last().unwrap(),
                    after,
                    "J4 — on_change last-fired with the pointer-authoritative color."
                );
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// J5 — TimePicker × C2. A wheel-tick control: each Scroll advances the pointed
// segment by ±1 FROM the current value. An external write between ticks is the
// base the next tick advances from (RELATIVE authority — the deliberate
// contrast with the absolute pointer drags), and the wrap invariant holds.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn time_picker_wheel_tick_advances_from_external_write_and_wraps() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Seed 10:30 (seconds hidden by default).
                let value = Signal::new(Time::from_hms(10, 30, 0));
                let (received, _watch) = common::watch_changes(&value);
                let mut tp = TimePicker::new(value.clone());

                // Paint to cache the segment hit-rects.
                let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, tp_bounds());
                let _ = paint_into_mock(&tp, tp_bounds());
                let hour_rect = tp.hour_segment_rect_for_test();
                assert!(
                    hour_rect.size.width > 0.0,
                    "hour segment rect populated by paint"
                );
                let hour_center = openapp_geo::space::Point::new(
                    hour_rect.origin.x + hour_rect.size.width * 0.5,
                    hour_rect.origin.y + hour_rect.size.height * 0.5,
                );

                // A first wheel tick over the hour: 10 → 11 (advances from seed).
                assert_eq!(
                    dispatch(&scope, &tp, &scroll_at(hour_center, 1.0)),
                    EventResult::Handled
                );
                let t1 = value.peek();
                assert!(
                    t1.hour == 11 && t1.minute == 30,
                    "J5 — a wheel tick advances the hour from the seed (10→11), minute \
                     untouched. Got {:02}:{:02}.",
                    t1.hour,
                    t1.minute
                );

                // ADVERSITY — external write between ticks: 23:45 (hour at the
                // wrap boundary, minute moved off the seed).
                value.set(Time::from_hms(23, 45, 0));

                // The next wheel tick over the hour must advance FROM the external
                // write (23 → 0, wrapping) — NOT from the pre-adversity 11 (which
                // would give 12).
                assert_eq!(
                    dispatch(&scope, &tp, &scroll_at(hour_center, 1.0)),
                    EventResult::Handled
                );
                let t2 = value.peek();

                // (relative authority + wrap invariant)
                assert!(
                    t2.hour == 0,
                    "J5 (relative authority + wrap) — the tick advances FROM the external \
                     write (23) and WRAPS 23→0; it must NOT advance from the stale \
                     pre-adversity value (11→12). Got hour {}.",
                    t2.hour
                );
                // (un-ticked segment honors the external write)
                assert!(
                    t2.minute == 45,
                    "J5 — the un-ticked MINUTE reflects the EXTERNAL write (45), not the \
                     seed (30). Got minute {}.",
                    t2.minute
                );
                // (wrap invariant — the tick writes canonical in-range fields:
                //  hour 0..=23, minute/second 0..=59 — the `rem_euclid` result)
                assert!(
                    t2.hour <= 23 && t2.minute <= 59 && t2.second <= 59,
                    "J5 — the wheel-tick result stays canonical (hour 0..=23, minute/second \
                     0..=59). Got {:02}:{:02}:{:02}.",
                    t2.hour,
                    t2.minute,
                    t2.second
                );

                openapp_signals::SignalRuntime::flush();
                assert_eq!(*received.borrow().last().unwrap(), t2);
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// FRAMEDUMP (owner-mandated) — the representative ColorPicker cell rendered
// through a live HeadlessHarness at rest / mid-drag-under-external-write /
// settled. sv_rect spans the full width and the top square of the bounds, so
// the drag targets are taken as fractions of the mounted picker bounds.
// ═══════════════════════════════════════════════════════════════════════════
fn framedump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/J")
}

#[test]
fn framedump_color_picker_sv_drag_authority_over_external_write() {
    let (sat_after, dir) = on_main(|| {
        let dir = framedump_dir();
        let color = Signal::new(Color::from_hsv(200.0, 0.7, 0.7, 1.0));
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle and hands each rebuild a fresh clone of the SAME cell, so the
        // mid-drag external write below still targets the picker's signal.
        let color_build = color.clone();
        let build = move || WidgetApp::root(ColorPicker::new(color_build.clone()));
        let app = WidgetApp::new(build);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: CP_W,
                height: CP_H,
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
        let b = h.widget_bounds(root).expect("picker bounds");
        // sv_rect = top square, full width. Target points well inside it (the
        // SV field height is >= width * ~0.83 for this aspect, so y < 0.6*width
        // is safely inside).
        let sv_pt = |s: f32, v: f32| {
            openapp_geo::space::Point::new(
                b.origin.x + s * b.size.width,
                b.origin.y + (1.0 - v) * (b.size.width),
            )
        };

        openapp_widgets_testkit::dump(
            &mut // (1) REST — seed color.
        h,
            "adversarial_framedumps/J/J_color_picker_1_rest",
        )
        .expect("scenario dump");

        // Grab the SV field high-saturation, then an external write lands.
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown::new(sv_pt(0.85, 0.85)).build(),
        );
        color.set(Color::from_hsv(40.0, 0.95, 0.95, 0.4)); // external write mid-drag

        // Continue the drag to low-saturation → pointer authority re-asserts.
        h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(sv_pt(0.4, 0.5)).build());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(
            &mut // (2) MID-DRAG under the external write — the SV thumb + field reflect
        //     the POINTER (s,v), with the external hue tinting the field.
        h,
            "adversarial_framedumps/J/J_color_picker_2_mid_drag_external_write",
        )
        .expect("scenario dump");
        let sat_after = color.peek().saturation();

        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(sv_pt(0.4, 0.5)).build());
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
            "adversarial_framedumps/J/J_color_picker_3_settled",
        )
        .expect("scenario dump");

        (sat_after, dir)
    });

    assert!(
        (sat_after - 0.4).abs() < 0.08,
        "framedump — the drag re-asserted the pointer saturation (~0.4) over the \
         external write (0.95). Got {sat_after}."
    );
    assert!(
        framedump_dir()
            .join("J_color_picker_2_mid_drag_external_write/frame.png")
            .exists(),
        "framedump — the mid-drag evidence PNG must be on disk."
    );
    eprintln!(
        "card-J color-picker framedumps written to {}",
        dir.display()
    );
}
