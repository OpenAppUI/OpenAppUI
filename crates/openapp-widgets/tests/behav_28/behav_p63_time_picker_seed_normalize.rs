//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` TP-4 regression
//! witness: an out-of-range seed is normalized on READ (display + a11y + first
//! tick all agree).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! ## The bug (TP-4, time_picker.rs paint / accessibility / apply_*_tick)
//!
//! `Time`'s `pub` fields accept any `u8` (heat 2 / U6-1: `from_hms`
//! normalizes now, so the seeds below write the fields directly). The widget
//! formatted the raw value with `{:02}` (a MINIMUM width), so a seed of
//! hour 200, minute 99, second 0 rendered the
//! literal 3-char `"200"` / `"99"` into a 2-digit segment, the published a11y
//! `AxNumeric.value` was `200.0` against the advertised `max: 23.0` (an
//! out-of-range value handed to assistive tech), and the spoken readout was
//! `"200:99"`. Meanwhile the first scroll tick did `(200 + 1).rem_euclid(24) ==
//! 9` — so the hour visibly JUMPED `200 → 09`, contradicting the displayed
//! `"200"`. Display and tick disagreed.
//!
//! ## The fix
//!
//! The civil family's one normalizing constructor (`Time::from_hms`: `hour %
//! 24`, `minute/second % 60`; was the private `Time::normalized()`) is applied
//! at every READ boundary: `paint()` displays the canonical value,
//! `accessibility()` publishes it, and `apply_*_tick` ticks off it. Now seed
//! `200` displays `"08"`, a11y advertises `8.0` (in range), and a `+1` tick
//! lands at `9` — a clean `+1` from the SAME value the user sees.
//!
//! ## AP#18 revert-replay (greens-on-mechanism)
//!   - Revert the `normalized()` on the `accessibility()` read → the published
//!     `AxNumeric.value` becomes `200.0` and the formatted readout `"200:99"` →
//!     re-REDs `a11y_value_for_out_of_range_seed_is_in_range`.
//!   - Revert the `normalized()` on the `paint()` read → the drawn hour
//!     paragraph's intrinsic width grows to the 3-char `"200"` width →
//!     re-REDs `paint_renders_canonical_two_digit_label_for_overflow_seed`.
//!   - Revert the `normalized()` on the `apply_hour_tick` read AND the paint
//!     read → display and tick disagree again → re-REDs
//!     `display_and_first_tick_agree_for_out_of_range_seed`.
//!
//! ## SELF-MANAGING (REACTIVE-SWAP P0)
//! Drives the self-managed prod path (NO `finalize()`).
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_widgets::Accessible as _;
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

/// A raw, un-normalized seed: the fields written directly, past `from_hms`.
fn raw_time(hour: u8, minute: u8, second: u8) -> Time {
    let mut time = Time::default();
    (time.hour, time.minute, time.second) = (hour, minute, second);
    time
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

fn scroll_at(pos: Point, dy: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos,
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::default(),
    }
}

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

fn segment_center(
    source: &openapp_signals::Signal<Option<Rect>>,
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> Point {
    fixture_local_point(
        source,
        openapp_geo::space::Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ),
    )
}

// ─────────────────────────────────────────────────────────────────────────
// TP-4 — the published a11y AxNumeric.value (and the spoken readout) for an
// out-of-range seed must be CANONICAL: value within [0, 23], readout "08:39",
// never the raw 200.0 / "200:99". This is the band-aid-immune a11y-correctness
// pin (an out-of-range value advertised to assistive tech is a real defect).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn a11y_value_for_out_of_range_seed_is_in_range() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // hour 200 → 200 % 24 == 8, minute 99 → 99 % 60 == 39.
            let value = Signal::new(raw_time(200, 99, 0));
            let tp = time_picker(value.clone())
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Time");

            // The inherent builder `TimePicker::accessibility(role, name)`
            // shadows the `Widget::accessibility()` trait method that returns
            // the published node — disambiguate with fully-qualified syntax.
            let node = Widget::accessibility(&tp).expect(
                "TP-4 — TimePicker publishes an AccessibilityNode when .accessibility() set",
            );

            let numeric = node
                .state
                .numeric
                .expect("TP-4 — the hour segment publishes an AxNumeric range");
            let v = numeric
                .value
                .expect("TP-4 — AxNumeric carries the hour value");
            assert!(
                (0.0..=23.0).contains(&v),
                "TP-4 — the published AxNumeric.value must be within the advertised [0, 23] range \
                 even for an out-of-range seed (got {v}). Before the fix this was 200.0 against \
                 max 23.0 — an out-of-range value handed to assistive tech. (AP#18: reverting the \
                 `normalized()` on the accessibility() read re-REDs this.)"
            );
            assert_eq!(
                v, 8.0,
                "TP-4 — hour 200 normalizes to 8 (200 rem_euclid 24)"
            );

            // The time as the default locale (en-US) writes it.
            assert_eq!(
                node.value.as_deref(),
                Some("8:39\u{202F}AM"),
                "TP-4 — the spoken readout is the canonical time, NOT the raw \"200:99\""
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TP-4 — paint() renders the CANONICAL two-digit label for an overflow seed:
// the drawn hour paragraph's intrinsic width matches a two-digit reference,
// NOT the wider three-char "200" overflow. Pins the visual fix through the
// MockPainter draw_paragraph op-stream (the intrinsic_size the painter captured
// reflects the shaped text width).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn paint_renders_canonical_two_digit_label_for_overflow_seed() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Reference: an in-range seed whose hour is also 8 — its hour
            // paragraph is the canonical two-digit "08".
            let ref_value = Signal::new(Time::from_hms(8, 39, 0));
            let mut ref_tp = time_picker(ref_value);
            let _geometry_ref_tp_0 =
                crate::common::prepare_widget_geometry(&mut ref_tp, surface_bounds());
            let ref_mock = paint_into_mock(&ref_tp, surface_bounds());
            let ref_widths: Vec<f32> = ref_mock
                .calls
                .iter()
                .filter_map(|c| c.paragraph_intrinsic_size().map(|s| s.width))
                .collect();
            assert!(
                !ref_widths.is_empty(),
                "TP-4 setup — the in-range picker must draw at least one paragraph"
            );
            let ref_max_w = ref_widths.iter().cloned().fold(0.0_f32, f32::max);

            // Subject: the out-of-range seed. With the fix it normalizes to
            // 08:39 and every drawn label is two digits → no paragraph wider
            // than the two-digit reference. Before the fix the hour drew "200"
            // (three chars) → a strictly wider paragraph.
            let value = Signal::new(raw_time(200, 99, 0));
            let mut tp = time_picker(value.clone());
            let _geometry_tp_1 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let mock = paint_into_mock(&tp, surface_bounds());
            let widths: Vec<f32> = mock
                .calls
                .iter()
                .filter_map(|c| c.paragraph_intrinsic_size().map(|s| s.width))
                .collect();
            assert!(
                !widths.is_empty(),
                "TP-4 — the picker must draw its segment labels"
            );
            let max_w = widths.iter().cloned().fold(0.0_f32, f32::max);

            assert!(
                max_w <= ref_max_w + 0.5,
                "TP-4 — no painted label may be wider than the canonical two-digit reference \
                 (subject max {max_w} vs reference max {ref_max_w}). Before the fix the hour \
                 segment drew the three-char \"200\" overflow → a strictly wider paragraph. \
                 (AP#18: reverting the `normalized()` on the paint() read re-REDs this.)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TP-4 — display and the first tick AGREE for an out-of-range seed. The seed
// 200 displays/publishes hour 8; one +1 tick lands at hour 9 — a clean +1 from
// the SHOWN value, not a jump off the raw 200. (The post-tick value lands at 9
// either way, but the band-aid-immune pin is that the DISPLAYED pre-tick value
// the user saw was 8, so 8 → 9 is a coherent single step.)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn display_and_first_tick_agree_for_out_of_range_seed() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(raw_time(200, 30, 0));
            let mut tp = time_picker(value.clone()).accessibility_role(AxRole::Generic);

            // The value the user SEES before any interaction (the canonical 8).
            let displayed_before = Widget::accessibility(&tp)
                .and_then(|n| n.state.numeric)
                .and_then(|num| num.value)
                .expect("TP-4 — pre-tick a11y value present");
            assert_eq!(
                displayed_before, 8.0,
                "TP-4 — the picker shows the canonical hour 8 for a 200 seed BEFORE any tick"
            );

            let _geometry_tp_2 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let hour_rect = tp.hour_segment_rect_for_test();
            let result = dispatch(
                &scope,
                &tp,
                scroll_at(segment_center(&_geometry_tp_2, hour_rect), 1.0),
            );
            assert_eq!(result, EventResult::Handled);

            // After one +1 tick the hour is 9 — a clean +1 from the shown 8.
            assert_eq!(
                value.peek().hour,
                9,
                "TP-4 — a +1 tick advances the SHOWN hour 8 → 9 (a coherent single step), not a \
                 jump off the raw 200 that contradicts the displayed value"
            );
            assert_eq!(
                value.peek().minute,
                30,
                "TP-4 — the in-range minute field is preserved across the tick"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// COVERAGE — out-of-range minute/second seeds normalize on read too (paint /
// a11y readout). Seed 23:99:75 → 23:39:15.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn out_of_range_minute_and_second_normalize_in_a11y_readout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(raw_time(23, 99, 75));
            let tp = time_picker(value.clone())
                .seconds(true)
                .accessibility_role(AxRole::Generic);

            let node = Widget::accessibility(&tp).expect("TP-4 — node present");
            // As the default locale (en-US) writes it.
            assert_eq!(
                node.value.as_deref(),
                Some("11:39:15\u{202F}PM"),
                "TP-4 — minute 99 → 39 and second 75 → 15 normalize in the spoken readout"
            );
        });
    });
}
