//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` TP-3 regression
//! witness: a no-op scroll over a segment must BUBBLE, not be swallowed.**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! ## The bug (TP-3, time_picker.rs handle() Scroll arm)
//!
//! The Scroll arm hit-tested ONLY on position and returned
//! `EventResult::Handled` UNCONDITIONALLY whenever the pointer was over a
//! segment — but `apply_*_tick` early-returns with NO effect when the vertical
//! delta is zero (`delta_y == 0.0`). So a pure-horizontal trackpad swipe
//! (`delta_x != 0.0`, `delta_y == 0.0`) over the picker changed nothing yet was
//! reported `Handled`, so the dispatch BUBBLE phase to an ancestor was skipped
//! and a horizontally-scrollable `ScrollArea` wrapping the picker never panned.
//!
//! ## The fix
//!
//! `apply_*_tick` now returns `bool` (`true` iff it actually wrote the bound
//! signal), and the Scroll arm returns `Handled` ONLY when the tick applied —
//! a no-op (zero-vertical) tick returns `Ignored` so it bubbles.
//!
//! ## AP#18 revert-replay (greens-on-mechanism)
//!   - Revert the handle() arm to `Handled` unconditionally (drop the `applied`
//!     bool propagation) → `horizontal_scroll_over_segment_bubbles_as_ignored`
//!     re-REDs (the result becomes `Handled`).
//!   - The value-unchanged arm holds independently of the fix (a no-op tick
//!     never writes), pinning that the *only* change is the Handled→Ignored
//!     classification, NOT a behavioral value regression.
//!
//! ## SELF-MANAGING (REACTIVE-SWAP P0)
//! Drives the self-managed prod path (NO `finalize()`); the hit-rect is primed
//! via `paint_into_mock` then a Scroll is dispatched through the real
//! `handle()`.
//!
//! ## DO NOT
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT weaken/invert its
//! assertions. Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp_geo::Size;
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

/// A Scroll with an explicit (dx, dy) pair at `pos`.
fn scroll_at(pos: Point, dx: f32, dy: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos,
        delta_x: dx,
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
// TP-3 — a pure-horizontal scroll (delta_x != 0, delta_y == 0) over the hour
// segment is a no-op, so it must return `Ignored` (and bubble to a panning
// ancestor), NOT be swallowed as `Handled`. The bound value is untouched.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn horizontal_scroll_over_segment_bubbles_as_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());

            let _geometry_tp_0 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let hour_rect = tp.hour_segment_rect_for_test();
            assert!(
                hour_rect.size.width > 0.0,
                "TP-3 setup — the hour segment must have a non-empty cached rect after paint"
            );

            // A horizontal-only swipe over the hour segment.
            let result = dispatch(
                &scope,
                &tp,
                scroll_at(segment_center(&_geometry_tp_0, hour_rect), 5.0, 0.0),
            );

            assert_eq!(
                result,
                EventResult::Ignored,
                "TP-3 — a pure-horizontal scroll (delta_y == 0) over the hour segment changes \
                 nothing, so it must be Ignored (and bubble to a panning ancestor), NOT swallowed \
                 as Handled. (AP#18: reverting the `applied`-bool propagation in the Scroll arm \
                 makes this Handled → re-REDs.)"
            );
            assert_eq!(
                value.peek().hour,
                10,
                "TP-3 — a no-op horizontal scroll must leave the bound Time unchanged"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TP-3 — a fully zero-delta scroll over the MINUTE segment is likewise a no-op
// → Ignored, value preserved. (The minute arm shares the same propagation.)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn zero_delta_scroll_over_minute_segment_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());

            let _geometry_tp_1 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let min_rect = tp.minute_segment_rect_for_test();

            let result = dispatch(
                &scope,
                &tp,
                scroll_at(segment_center(&_geometry_tp_1, min_rect), 0.0, 0.0),
            );

            assert_eq!(
                result,
                EventResult::Ignored,
                "TP-3 — a zero-delta scroll over the minute segment is a no-op → Ignored"
            );
            assert_eq!(
                (value.peek().hour, value.peek().minute),
                (10, 30),
                "TP-3 — a zero-delta scroll leaves the bound Time unchanged"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CONTROL — a REAL vertical scroll over the hour segment still applies and is
// Handled (the fix must not break the working vertical path). This pins that
// the Handled→Ignored split is keyed on "did the tick write", not on the axis.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn vertical_scroll_still_handled_and_applies() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(Time::from_hms(10, 30, 0));
            let mut tp = time_picker(value.clone());

            let _geometry_tp_2 = crate::common::prepare_widget_geometry(&mut tp, surface_bounds());
            let _ = paint_into_mock(&tp, surface_bounds());
            let hour_rect = tp.hour_segment_rect_for_test();

            // A horizontal-AND-vertical swipe: the vertical component is real,
            // so this MUST still tick + be Handled (delta_x rides along).
            let result = dispatch(
                &scope,
                &tp,
                scroll_at(segment_center(&_geometry_tp_2, hour_rect), 5.0, 1.0),
            );

            assert_eq!(
                result,
                EventResult::Handled,
                "TP-3 control — a scroll with a real vertical component is still Handled even \
                 with a horizontal delta_x riding along"
            );
            assert_eq!(
                value.peek().hour,
                11,
                "TP-3 control — the vertical tick still increments the hour 10 → 11"
            );
        });
    });
}
