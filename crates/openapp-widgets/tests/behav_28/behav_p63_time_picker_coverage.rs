//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` coverage-close
//! BEHAVIORAL suite (p63-04).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Additive coverage-close for `crates/openapp-widgets/src/time_picker.rs`.
//! The hour/minute increment + wraparound + TP-3 bubble + TP-4 normalize arms
//! are pinned by the sibling `behav_p63_time_picker_*` witnesses; THIS file
//! closes the remaining uncovered production paths with band-aid-immune
//! BEHAVIORAL assertions (real MockPainter op-stream, computed segment rects,
//! the bound `Signal<Time>` value, `is_focusable()`, `type_name()` — never
//! source-string scraping):
//!
//!   1. `Time::default()` is midnight (`00:00:00`).
//!   2. The `.seconds(true)` builder → a THREE-segment paint (the
//!      seconds-segment paint arm + non-empty second-segment rect), and the
//!      second-segment scroll-tick path: `apply_second_tick` increment, the
//!      `59 → 0` upper wrap, the `0 → 59` lower wrap, and a no-op (zero-delta /
//!      horizontal) bubble.
//!   3. The `apply_minute_tick` DECREMENT (`dy < 0`) arm + its `on_change`.
//!   4. `.disabled(true)`: `handle()` Ignores a scroll, every `apply_*_tick`
//!      returns `false` and the bound value is frozen, and `is_focusable()` is
//!      `false`. An ENABLED picker is focusable.
//!   5. `handle()` rejection paths: an out-of-bounds scroll → `Ignored`
//!      (value frozen); a non-`Scroll` event (`MouseMove`) → `Ignored`; a
//!      scroll inside the widget bounds but in NO segment rect → `Ignored`.
//!   6. `layout()` honors the incoming constraints: a tight max smaller than
//!      the `132×28` intrinsic clamps DOWN; a loose max returns the intrinsic.
//!   7. `Widget::type_name()` is `"TimePicker"`.
//!
//! ## SELF-MANAGING (REACTIVE-SWAP P0)
//! Every interaction drives the self-managed prod path (NO `finalize()`): the
//! hit-rects are primed via `paint_into_mock` (the prime-via-paint idiom), then
//! a production `UiEvent` is dispatched through the real `handle()`.
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_widgets_testkit::TimePickerProbe as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_platform::Modifiers;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, UiEvent, Widget};

use openapp_widgets::{time_picker, Time, TimePicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const SURFACE_W: f32 = 132.0;
const SURFACE_H: f32 = 28.0;

fn fixture_local_point(
    source: &openapp_signals::Signal<Option<Rect>>,
    local: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> Point {
    let owner = openapp_widget::GeometryBounds::default();
    let _binding = openapp_widget::GeometryMount::bounds(&owner).bind(source.read_only());
    owner.to_committed(local)
}

fn surface_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

/// A `Scroll` event at `pos` with an explicit `(dx, dy)` pair.
fn scroll_at(pos: Point, dx: f32, dy: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos,
        delta_x: dx,
        delta_y: dy,
        modifiers: Modifiers::default(),
    }
}

fn center(
    source: &openapp_signals::Signal<Option<Rect>>,
    r: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> Point {
    fixture_local_point(
        source,
        openapp_geo::space::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        ),
    )
}

/// Dispatch `event` to `tp.handle(..)` through a real `EventCtx` inside a live
/// `SignalScope` — the established dispatch idiom (no popup queue, no
/// `finalize()`; the self-managed prod path).
fn dispatch(
    scope: &SignalScope,
    tp: &TimePicker,
    event: UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        tp.handle(&mut ctx, &event)
    })
}

// ─────────────────────────────────────────────────────────────────────────
// 1. Time::default() — midnight (00:00:00). The `Default` impl is the seed an
//    `unset` caller-owned `Signal::new(Time::default())` carries.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn time_default_is_midnight() {
    let d = Time::default();
    assert_eq!(
        (d.hour, d.minute, d.second),
        (0, 0, 0),
        "p63-04 — Time::default() is midnight 00:00:00"
    );
    // And a default-seeded picker paints "00" labels (two-digit canonical).
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::default());
            let mut tp = time_picker(value.clone());
            let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let mock = paint_into_mock(&tp, surface_bounds());
            let paragraphs = mock.paragraph_calls().count();
            // The segments are the default locale's (en-US, 12-hour) time fields.
            assert_eq!(
                paragraphs, 3,
                "p63-04 / w5-116 — a default (H/M-only) picker paints one label per \
                 field of the en-US time: hour, minute, day period"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2a. `.seconds(true)` → a THREE-segment paint: three paragraphs drawn, and a
//     NON-EMPTY cached second-segment rect (the `show_seconds` paint arm +
//     `segment_rect(2)`). H/M-only would draw two + a zero-sized seconds rect.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn seconds_true_paints_three_segments_with_nonempty_second_rect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Default (H/M) — the seconds rect is the zero-sized off-screen rect.
            let mut hm = time_picker(Signal::new(Time::from_hms(1, 2, 3)));
            let _geometry_hm_1 = crate::common::prepare_widget_geometry(&mut hm, surface_bounds());
            let hm_mock = paint_into_mock(&hm, surface_bounds());
            // H / M plus the en-US day period.
            assert_eq!(
                hm_mock.paragraph_calls().count(),
                3,
                "p63-04 / w5-116 — an H/M picker paints hour, minute and the en-US \
                 day period"
            );
            assert_eq!(
                hm.second_segment_rect_for_test().size.width,
                0.0,
                "p63-04 — with seconds hidden the second-segment rect is zero-width \
                 (its hit-test can never match)"
            );

            // seconds(true) — three paragraphs, non-empty seconds rect.
            let mut hms = time_picker(Signal::new(Time::from_hms(1, 2, 3))).seconds(true);
            let _geometry_hms_2 =
                crate::common::prepare_widget_geometry(&mut hms, surface_bounds());
            let hms_mock = paint_into_mock(&hms, surface_bounds());
            // H / M / S plus the en-US day period.
            assert_eq!(
                hms_mock.paragraph_calls().count(),
                4,
                "p63-04 / w5-116 — a `.seconds(true)` picker paints H / M / S and the \
                 en-US day period — the seconds paint arm"
            );
            let sec_rect = hms.second_segment_rect_for_test();
            assert!(
                sec_rect.size.width > 0.0,
                "p63-04 — `.seconds(true)` gives the second segment a non-empty rect"
            );
            // Digit fields have the same measured reservation, with
            // a token gap between them; the day period has its own text width.
            let hour = hms.hour_segment_rect_for_test();
            let minute = hms.minute_segment_rect_for_test();
            let gap =
                openapp_style::defaults::time_segment_gap(&openapp_style::SpacingScale::baseline());
            assert!((minute.size.width - hour.size.width).abs() < 0.001);
            assert!((sec_rect.size.width - hour.size.width).abs() < 0.001);
            assert!(
                (sec_rect.origin.x - (minute.origin.x + minute.size.width + gap)).abs() < 0.001,
                "p63-04 / w5-173 — seconds follows minutes by its token gap"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2b. The second-segment scroll-tick path: a Scroll over the seconds segment
//     routes to `apply_second_tick` — increment 3 → 4, wrap 59 → 0, and the
//     symmetric lower wrap 0 → 59. The hour/minute fields are preserved.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn second_scroll_increments_wraps_and_preserves_other_fields() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // increment 3 → 4, other fields preserved, on_change fires with the
            // new value (the seconds-tick `cb(next)` callback path).
            let value = Signal::new(Time::from_hms(10, 30, 3));
            let (seen, _watch) = common::watch_changes(&value);
            let mut tp = time_picker(value.clone()).seconds(true);
            let _geometry_tp_3 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let sec_center = center(&_geometry_tp_3, tp.second_segment_rect_for_test());

            let result = dispatch(&scope, &tp, scroll_at(sec_center, 0.0, 1.0));
            assert_eq!(
                result,
                EventResult::Handled,
                "p63-04 — a +1 Scroll over the seconds segment is Handled"
            );
            assert_eq!(
                value.peek().second,
                4,
                "p63-04 — Scroll(+1) over the seconds segment increments second 3 → 4 \
                 (apply_second_tick wrote the bound signal)"
            );
            assert_eq!(
                (value.peek().hour, value.peek().minute),
                (10, 30),
                "p63-04 — the seconds tick preserves the hour + minute fields"
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![Time::from_hms(10, 30, 4)],
                "p63-04 — on_change fires once with the new Time {{ second: 4, .. }} \
                 (the apply_second_tick `cb(next)` callback path)"
            );

            // upper wrap 59 → 0.
            let v2 = Signal::new(Time::from_hms(10, 30, 59));
            let mut tp2 = time_picker(v2.clone()).seconds(true);
            let _geometry_tp2_4 =
                crate::common::prepare_widget_geometry(&mut tp2, surface_bounds());
            let _ = paint_into_mock(&tp2, surface_bounds());
            let _ = dispatch(
                &scope,
                &tp2,
                scroll_at(
                    center(&_geometry_tp2_4, tp2.second_segment_rect_for_test()),
                    0.0,
                    1.0,
                ),
            );
            assert_eq!(
                v2.peek().second,
                0,
                "p63-04 — Scroll(+1) at second 59 WRAPS to 0 (rem_euclid(60))"
            );

            // lower wrap 0 → 59 (rem_euclid keeps the result non-negative).
            let v3 = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp3 = time_picker(v3.clone()).seconds(true);
            let _geometry_tp3_5 =
                crate::common::prepare_widget_geometry(&mut tp3, surface_bounds());
            let _ = paint_into_mock(&tp3, surface_bounds());
            let _ = dispatch(
                &scope,
                &tp3,
                scroll_at(
                    center(&_geometry_tp3_5, tp3.second_segment_rect_for_test()),
                    0.0,
                    -1.0,
                ),
            );
            assert_eq!(
                v3.peek().second,
                59,
                "p63-04 — Scroll(−1) at second 0 wraps to 59 (rem_euclid keeps it in 0..=59)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2c. A no-op (zero-delta) scroll over the seconds segment is Ignored (it
//     bubbles), and the value is untouched (the `apply_second_tick` dy==0
//     early-return → `false` → `Ignored`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn zero_delta_second_scroll_is_ignored_and_value_frozen() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 20));
            let mut tp = time_picker(value.clone()).seconds(true);
            let _geometry_tp_6 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());

            let result = dispatch(
                &scope,
                &tp,
                scroll_at(
                    center(&_geometry_tp_6, tp.second_segment_rect_for_test()),
                    7.0,
                    0.0,
                ),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "p63-04 — a zero-vertical scroll over the seconds segment is a no-op → Ignored"
            );
            assert_eq!(
                value.peek().second,
                20,
                "p63-04 — a no-op seconds scroll leaves the bound Time unchanged"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 3. The minute DECREMENT (`dy < 0`) arm of `apply_minute_tick`, plus its
//    `on_change` callback firing with the new value (30 → 29).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn minute_scroll_decrement_fires_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let (seen, _watch) = common::watch_changes(&value);
            let mut tp = time_picker(value.clone());

            let _geometry_tp_7 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let result = dispatch(
                &scope,
                &tp,
                scroll_at(
                    center(&_geometry_tp_7, tp.minute_segment_rect_for_test()),
                    0.0,
                    -1.0,
                ),
            );
            assert_eq!(result, EventResult::Handled);
            assert_eq!(
                value.peek().minute,
                29,
                "p63-04 — Scroll(−1) over the minute segment decrements minute 30 → 29"
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![Time::from_hms(10, 29, 0)],
                "p63-04 — on_change fires once with the decremented Time {{ minute: 29, .. }}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 4. `.disabled(true)`: handle() Ignores; every apply_*_tick returns false +
//    freezes the value; is_focusable() is false. An ENABLED picker is
//    focusable. Pins the `is_disabled.get()` early-returns in handle() +
//    apply_hour/minute/second_tick + is_focusable.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn disabled_picker_ignores_ticks_and_is_not_focusable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 15));
            let mut tp = time_picker(value.clone()).seconds(true).disabled(true);

            // is_focusable() is false when disabled.
            assert!(
                !tp.is_focusable(),
                "p63-04 — a disabled picker is NOT focusable"
            );

            // Every apply_*_tick returns false and writes nothing.
            assert!(
                !tp.probe_hour_tick(1.0),
                "p63-04 — apply_hour_tick on a disabled picker returns false"
            );
            assert!(
                !tp.probe_minute_tick(1.0),
                "p63-04 — apply_minute_tick on a disabled picker returns false"
            );
            assert!(
                !tp.probe_second_tick(1.0),
                "p63-04 — apply_second_tick on a disabled picker returns false"
            );

            // handle() Ignores a scroll over the hour segment, value frozen.
            let _geometry_tp_8 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let result = dispatch(
                &scope,
                &tp,
                scroll_at(
                    center(&_geometry_tp_8, tp.hour_segment_rect_for_test()),
                    0.0,
                    1.0,
                ),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "p63-04 — a disabled picker Ignores a scroll (handle early-return)"
            );
            assert_eq!(
                (value.peek().hour, value.peek().minute, value.peek().second),
                (10, 30, 15),
                "p63-04 — a disabled picker freezes the bound Time across a scroll"
            );

            // An ENABLED picker IS focusable (the `!is_disabled` true arm).
            let enabled = time_picker(Signal::new(Time::default()));
            assert!(
                enabled.is_focusable(),
                "p63-04 — an enabled picker is focusable"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 5a. An out-of-bounds scroll (above the widget) → Ignored, value frozen (the
//     cached-bounds early-reject in handle()).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn out_of_bounds_scroll_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());
            let _geometry_tp_9 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());

            // A point well ABOVE the widget bounds (y < origin.y).
            let above = openapp_geo::space::Point::new(SURFACE_W * 0.5, -50.0);
            let result = dispatch(&scope, &tp, scroll_at(above, 0.0, 1.0));
            assert_eq!(
                result,
                EventResult::Ignored,
                "p63-04 — a scroll OUTSIDE the cached widget bounds is Ignored (early reject)"
            );
            assert_eq!(
                value.peek().hour,
                10,
                "p63-04 — an out-of-bounds scroll leaves the bound Time unchanged"
            );

            // And a point to the RIGHT of the widget (x > origin.x + width).
            let right = openapp_geo::space::Point::new(SURFACE_W + 50.0, SURFACE_H * 0.5);
            let r2 = dispatch(&scope, &tp, scroll_at(right, 0.0, 1.0));
            assert_eq!(
                r2,
                EventResult::Ignored,
                "p63-04 — a scroll to the right of the widget bounds is Ignored"
            );
            assert_eq!(value.peek().hour, 10);
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 5b. A non-`Scroll` event (PointerMove) → Ignored (the `_ => Ignored` arm).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn non_scroll_event_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());
            let _geometry_tp_10 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());

            let mv = openapp_platform::input_recipe::MouseMove {
                pos: center(&_geometry_tp_10, tp.hour_segment_rect_for_test()),
                modifiers: Modifiers::default(),
            }
            .build();
            let result = dispatch(&scope, &tp, mv);
            assert_eq!(
                result,
                EventResult::Ignored,
                "p63-04 — a non-Scroll event (MouseMove) falls through handle()'s `_ => Ignored`"
            );
            assert_eq!(
                value.peek(),
                Time::from_hms(10, 30, 0),
                "p63-04 — a MouseMove never mutates the bound Time"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 5c. A scroll INSIDE the widget bounds but matching NO segment rect → the
//     `else { false }` arm → Ignored, value frozen. With seconds HIDDEN, the
//     right third of the row is outside both the hour (left half) and minute
//     (right half) — wait: H/M tile the whole row, so to hit "no segment" we
//     scroll over the seconds-region of a picker that does NOT show seconds.
//     The H/M segments are halves, so every in-bounds x IS in a segment. The
//     genuine no-segment case is the zero-WIDTH guard: a picker painted into a
//     ZERO-width surface has empty segment rects, so an in-bounds (degenerate)
//     scroll matches no `in_rect` (the `width > 0.0` guard) → false → Ignored.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn scroll_in_bounds_but_no_segment_match_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());

            // Paint into a ZERO-width surface: cached_bounds is a 0×H rect and
            // both segment rects have width 0 → the `in_rect` width>0 guard
            // rejects every match.
            let degenerate = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 0.0,
                    height: SURFACE_H,
                },
            };
            let _geometry_tp_11 = crate::common::prepare_widget_geometry(&mut tp, degenerate);
            let _ = paint_into_mock(&tp, degenerate);

            // A scroll exactly at the origin: x == origin.x and y in [0, H], so
            // it passes the cached-bounds reject (the boundary is inclusive via
            // `<` / `>`), but no zero-width segment rect matches → false →
            // Ignored.
            let at_origin = openapp_geo::space::Point::new(0.0, SURFACE_H * 0.5);
            let result = dispatch(&scope, &tp, scroll_at(at_origin, 0.0, 1.0));
            assert_eq!(
                result,
                EventResult::Ignored,
                "p63-04 — an in-bounds scroll matching NO (zero-width) segment rect hits the \
                 `else {{ false }}` arm → Ignored"
            );
            assert_eq!(
                value.peek().hour,
                10,
                "p63-04 — a no-segment-match scroll leaves the bound Time unchanged"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 6. layout() honors the incoming constraints: a tight max SMALLER than the
//    132×28 intrinsic clamps DOWN to the max; a loose (large) max returns the
//    intrinsic 132×28.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn layout_clamps_to_constraints() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tp = || time_picker(Signal::new(Time::default()));
            let theme = openapp_style::ComputedStyle::root_default();

            // Loose (large) max → intrinsic 132 × the one closed-field row
            // (card `w5-172`, ruling Q1(i)): the Body segments' line box + the
            // room around the Body LINE BOX (28 − line(Body)), never under 28
            // — 28 at Body, as every closed field.
            let body_line =
                openapp_widgets_testkit::line_box(openapp_style::DEFAULT_FONT_SIZE_BODY);
            let row = (body_line + (28.0 - body_line)).max(28.0);
            // The widest localized digit pair / day-period text plus
            // per-segment insets and gaps are reserved.
            let locale = openapp_widgets::Locale::default();
            let engine = openapp_text::TextLayoutEngine::new();
            let style =
                openapp_text::TextStyle::plain(theme.font_size, openapp_paint::Color::rgb(0, 0, 0));
            let advance = |text: &str| {
                openapp_paint::Paragraph::intrinsic_size(&engine.layout(
                    text,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                ))
                .width
            };
            let digits = openapp_i18n::format::number::symbols(&locale).digits;
            let digit_width = digits
                .iter()
                .map(|d| advance(&format!("{d}{d}")))
                .fold(0.0f32, f32::max);
            let parts = openapp_i18n::format::date::time_parts(13, 5, None, &locale);
            let morning = openapp_i18n::format::date::time_parts(0, 5, None, &locale);
            let widths: f32 = parts
                .iter()
                .map(|p| {
                    if p.field == openapp_i18n::format::date::TimeField::DayPeriod {
                        advance(&p.text).max(advance(
                            &morning
                                .iter()
                                .find(|p| {
                                    p.field == openapp_i18n::format::date::TimeField::DayPeriod
                                })
                                .unwrap()
                                .text,
                        ))
                    } else {
                        digit_width
                    }
                })
                .sum();
            let expected_width = widths
                + 2.0
                    * parts.len() as f32
                    * openapp_style::defaults::time_segment_inset(&theme.spacing)
                + parts.len().saturating_sub(1) as f32
                    * openapp_style::defaults::time_segment_gap(&theme.spacing)
                + 2.0 * openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

            // Heat 3 / U5-1 b2: the connected solve's answer.
            let loose = openapp_widgets_testkit::Solve::new(BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: 1000.0,
                    height: 1000.0,
                },
            })
            .size(tp);
            // Heat 3 / U5-1 c — a door-measured leaf reports a whole-pixel
            // width (the solve's P4.15.13 fits-reconciliation `ceil`); was the
            // exact segment sum while the picker rode the no-hook fallback.
            assert_eq!(
                loose,
                Size {
                    width: expected_width.ceil(),
                    height: row,
                },
                "p63-04 — with a loose max the picker reports its measured segments × the field row"
            );

            // A slot smaller than the intrinsic → the picker takes the slot.
            // (Heat 3 / U5-1 b2: was a loose max the legacy `layout()` clamped
            // to; the connected solve lets a loose axis overflow, so the
            // surface-decides arm offers a definite slot.)
            let tight = openapp_widgets_testkit::Solve::new(BoxConstraints::tight(Size {
                width: 60.0,
                height: 20.0,
            }))
            .size(tp);
            assert_eq!(
                tight,
                Size {
                    width: 60.0,
                    height: 20.0,
                },
                "p63-04 — a max smaller than the intrinsic clamps the reported size DOWN \
                 (c.constrain), proving the surface decides the final extent"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 7. Widget::type_name() is "TimePicker".
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn type_name_is_time_picker() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tp = time_picker(Signal::new(Time::default()));
            assert_eq!(
                Widget::type_name(&tp),
                "TimePicker",
                "p63-04 — TimePicker::type_name() is the stable \"TimePicker\" tag"
            );
        });
    });
}
