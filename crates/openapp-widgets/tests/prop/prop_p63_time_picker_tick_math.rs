//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` tick-math +
//! segment-geometry PROPERTY suite (robustness / breadth).**
//!
//! Covers the ledger proptest targets for `time_picker`:
//!
//! 1. **Hour wrap** — for any `u8` hour seed and any nonzero `dy`, one
//!    `apply_hour_tick` lands in `0..=23`, equals `(seed%24 + signum(dy))
//!    rem_euclid 24`, preserves the (normalized) minute/second, and composing
//!    24 `+1` ticks is the identity (cyclic group of order 24).
//! 2. **Minute / second wrap** — same shape on `0..=59`, no carry into the
//!    other fields, period 60.
//! 3. **Out-of-range seeds (TP-4)** — for ANY `u8` seed (incl. hour `24..=255`,
//!    minute/second `60..=255`) the tick never panics and the result is in
//!    canonical range; the normalize-on-read is what makes this total.
//! 4. **Segment geometry** — for any finite bounds and `show_seconds`, the
//!    numeric rects are non-overlapping, equally sized after reserving token
//!    gaps, and reach the content edges; a zero-width surface yields
//!    zero-width (un-hittable) rects.
//!
//! All assertions read back through the PUBLIC API: the bound `Signal<Time>`
//! after a real `apply_*_tick`, and the `*_segment_rect_for_test` seams after a
//! real `paint`. Signal ops run on the singleton worker thread (`on_main`) so
//! the main-thread-pinned runtime stays happy.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widgets_testkit::TimePickerProbe as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{time_picker, Time};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE_H: f32 = 28.0;

fn bounds_of(w: f32, h: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn dir_of(dy: f32) -> i32 {
    if dy > 0.0 {
        1
    } else {
        -1
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tick math — hour / minute / second wrap, out-of-range seeds, cyclic period.
// One TestRunner inside a single on_main so every signal op is on the worker.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tick_math_properties() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });

        // ── Hour tick over ANY u8 seed (TP-4: never panics, lands in range). ──
        runner
            .run(
                &(any::<u8>(), any::<u8>(), any::<u8>(), -1000.0f32..1000.0f32),
                |(h, m, s, raw_dy)| {
                    // Avoid the zero-delta no-op (its own arm is tested
                    // behaviorally in the TP-3 witness).
                    let dy = if raw_dy == 0.0 { 1.0 } else { raw_dy };
                    let dir = dir_of(dy);

                    let scope = SignalScope::new();
                    scope.run(|| {
                        let value = Signal::new(Time::from_hms(h, m, s));
                        let tp = time_picker(value.clone());
                        let applied = tp.probe_hour_tick(dy);
                        prop_assert!(applied, "a nonzero hour tick must report it wrote");

                        let out = value.peek();
                        // (a) result in canonical range.
                        prop_assert!(out.hour <= 23, "hour in 0..=23, got {}", out.hour);
                        // (b) equals the canonical formula off the normalized seed.
                        let want = ((h as i32 % 24) + dir).rem_euclid(24) as u8;
                        prop_assert_eq!(out.hour, want);
                        // (c) the un-ticked fields equal the NORMALIZED seed
                        //     (no carry; the read normalizes them too).
                        prop_assert_eq!(out.minute, (m as i32 % 60) as u8);
                        prop_assert_eq!(out.second, (s as i32 % 60) as u8);
                        Ok(())
                    })?;
                    Ok(())
                },
            )
            .unwrap();

        // ── Minute / second tick over ANY u8 seed (no carry into hour). ──
        runner
            .run(
                &(any::<u8>(), any::<u8>(), any::<u8>(), -1000.0f32..1000.0f32),
                |(h, m, s, raw_dy)| {
                    let dy = if raw_dy == 0.0 { 1.0 } else { raw_dy };
                    let dir = dir_of(dy);

                    let scope = SignalScope::new();
                    scope.run(|| {
                        // minute
                        let v1 = Signal::new(Time::from_hms(h, m, s));
                        let tp1 = time_picker(v1.clone());
                        prop_assert!(tp1.probe_minute_tick(dy));
                        let o1 = v1.peek();
                        prop_assert!(o1.minute <= 59, "minute in 0..=59");
                        prop_assert_eq!(o1.minute, ((m as i32 % 60) + dir).rem_euclid(60) as u8);
                        prop_assert_eq!(o1.hour, (h as i32 % 24) as u8, "no carry into hour");
                        prop_assert_eq!(o1.second, (s as i32 % 60) as u8, "second untouched");

                        // second
                        let v2 = Signal::new(Time::from_hms(h, m, s));
                        let tp2 = time_picker(v2.clone()).seconds(true);
                        prop_assert!(tp2.probe_second_tick(dy));
                        let o2 = v2.peek();
                        prop_assert!(o2.second <= 59, "second in 0..=59");
                        prop_assert_eq!(o2.second, ((s as i32 % 60) + dir).rem_euclid(60) as u8);
                        prop_assert_eq!(o2.hour, (h as i32 % 24) as u8, "no carry into hour");
                        prop_assert_eq!(o2.minute, (m as i32 % 60) as u8, "minute untouched");
                        Ok(())
                    })?;
                    Ok(())
                },
            )
            .unwrap();

        // ── Cyclic period: 24 +1 hour ticks is identity, 60 +1 minute ticks
        //    is identity (from an in-range seed). ──
        runner
            .run(&(0u8..24, 0u8..60, 0u8..60), |(h, m, s)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let value = Signal::new(Time::from_hms(h, m, s));
                    let tp = time_picker(value.clone());
                    for _ in 0..24 {
                        tp.probe_hour_tick(1.0);
                    }
                    prop_assert_eq!(value.peek().hour, h, "24 +1 hour ticks is identity");

                    let vm = Signal::new(Time::from_hms(h, m, s));
                    let tpm = time_picker(vm.clone());
                    for _ in 0..60 {
                        tpm.probe_minute_tick(1.0);
                    }
                    prop_assert_eq!(vm.peek().minute, m, "60 +1 minute ticks is identity");
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();

        // ── +1 then -1 is identity (from an in-range seed). ──
        runner
            .run(&(0u8..24, 0u8..60, 0u8..60), |(h, m, s)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let value = Signal::new(Time::from_hms(h, m, s));
                    let tp = time_picker(value.clone());
                    tp.probe_hour_tick(1.0);
                    tp.probe_hour_tick(-1.0);
                    prop_assert_eq!(
                        value.peek(),
                        Time::from_hms(h, m, s),
                        "+1 then -1 == identity"
                    );
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Segment geometry — token gaps, non-overlapping, equal numeric widths, reaches edges;
// zero-width surface → zero-width rects. Pure paint (no signal write inside the
// inner loop besides construction), still under on_main for the runtime pin.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn segment_geometry_properties() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(&(0.0f32..4096.0, any::<bool>()), |(w, show_seconds)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    // The segments are the format locale's time fields, so this
                    // property (the H/M(/S) arithmetic) runs under a 24-hour
                    // locale; the 12-hour shape's segments are pinned by behav_28
                    // `behav_w5116_*`.
                    let _service =
                        openapp_i18n::install_locale_service("en-GB".parse().expect("en-GB"));
                    let value = Signal::new(Time::from_hms(1, 2, 3));
                    let mut tp = time_picker(value).seconds(show_seconds);
                    let _geometry_tp_0 =
                        crate::common::prepare_widget_geometry(&mut tp, bounds_of(w, SURFACE_H));
                    let _ = paint_into_mock(&tp, bounds_of(w, SURFACE_H));

                    let hour = tp.hour_segment_rect_for_test();
                    let minute = tp.minute_segment_rect_for_test();
                    let second = tp.second_segment_rect_for_test();
                    let count = if show_seconds { 3.0 } else { 2.0 };
                    let inner = openapp_geo::BoxInsets::new(
                        openapp_geo::Insets::uniform(1.0),
                        openapp_geo::Insets::ZERO,
                    )
                    .content_rect(bounds_of(w, SURFACE_H));
                    // A `spacing.sm` gap separates the segments, shrinking only to
                    // fit tiny boxes.
                    let gap = openapp_style::Theme::light()
                        .spacing
                        .sm
                        .min(inner.size.width / (count - 1.0));
                    let seg_w = (inner.size.width - gap * (count - 1.0)).max(0.0) / count;
                    let right = inner.origin.x + inner.size.width;

                    // Each numeric segment shares the content left after reserving gaps.
                    prop_assert!((hour.size.width - seg_w).abs() < 1e-3);
                    prop_assert!((minute.size.width - seg_w).abs() < 1e-3);
                    // No NaN / negative widths.
                    prop_assert!(hour.size.width >= 0.0 && hour.size.width.is_finite());
                    prop_assert!(minute.size.width >= 0.0 && minute.size.width.is_finite());

                    // Exactly one token gap between hour and minute.
                    prop_assert!(
                        ((hour.origin.x + hour.size.width + gap) - minute.origin.x).abs() < 1e-3,
                        "hour.right plus the token gap must reach minute.left"
                    );

                    if show_seconds {
                        prop_assert!((second.size.width - seg_w).abs() < 1e-3);
                        prop_assert!(
                            ((minute.origin.x + minute.size.width + gap) - second.origin.x).abs()
                                < 1e-3,
                            "minute.right plus the token gap must reach second.left"
                        );
                        // Union == bounds.
                        prop_assert!(
                            ((second.origin.x + second.size.width) - right).abs() < 1e-3,
                            "second.right must reach bounds.right"
                        );
                    } else {
                        // Hidden seconds → zero-width (un-hittable) rect.
                        prop_assert_eq!(second.size.width, 0.0);
                        prop_assert!(
                            ((minute.origin.x + minute.size.width) - right).abs() < 1e-3,
                            "minute.right must reach bounds.right when seconds hidden"
                        );
                    }

                    // Zero-width surface → zero-width rects (no hit possible).
                    if w == 0.0 {
                        prop_assert_eq!(hour.size.width, 0.0);
                        prop_assert_eq!(minute.size.width, 0.0);
                    }
                    {
                        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                        openapp_test_worker::reset_registry::declare(
                            registry,
                            openapp_i18n::__test_resets(),
                        )
                        .expect("register locale owner");
                        registry
                            .reset_selected(&["openapp_i18n::locale_service::signals"])
                            .expect("reset locale after teardown")
                    };
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();
    });
}
