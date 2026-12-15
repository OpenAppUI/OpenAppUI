//! **D6 — an unprepared interaction-geometry query is LOUD.**
//!
//! Card D6 deleted the silent origin-zero paint/hit-test fallbacks (R2's
//! SegmentedControl/TabPanel/RadioGroup `cached_bounds`, R4's Menu/VirtualList
//! `row_at` origin-zero), which quietly let a widget painted OUTSIDE the runtime
//! observe an unprepared prepared-geometry cache. In their place the framework
//! carries ONE loud guard ([`openapp_widget::assert_geometry_prepared`], and the
//! `GeometryBounds::require_prepared` accessor built on it): a paint or hit-test
//! that reads a prepared-geometry cache before preparation panics in debug with
//! [`openapp_widget::UNPREPARED_GEOMETRY_MSG`] instead of returning a silent
//! origin-zero / empty answer.
//!
//! These two witnesses pin the two ends of the contract on a real production
//! paint path (SegmentedControl's paint reads its prepared band cache — the R2
//! paint-time recompute fallback was removed):
//!
//!  * a RAW `Renderable::paint` over a never-prepared control trips the guard;
//!  * the testkit's `paint_into_mock` (which prepares geometry first, mirroring
//!    the mounted runtime's layout→prepare→paint ordering) does NOT — a real
//!    paint reaches the painter.
//!
//! Band-aid immunity: the should-panic arm asserts the CANONICAL message, so a
//! future re-introduced silent fallback (which would make the raw paint return
//! quietly instead of panicking) re-reds it; the not-loud arm asserts the
//! control actually painted its track, so a guard that fired even after
//! preparation re-reds it.

#![forbid(unsafe_code)]

#[cfg(debug_assertions)]
use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
#[cfg(debug_assertions)]
use openapp_geo::WidgetId;
#[cfg(debug_assertions)]
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::mock::PaintCall;
#[cfg(debug_assertions)]
use openapp_paint::Painter;
use openapp_signals::{Signal, SignalScope};
#[cfg(debug_assertions)]
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::segmented_control;

use crate::common;
use crate::common::on_main;

fn strip() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: 32.0,
        },
    }
}

/// A RAW `Renderable::paint` (the bare path the runtime never reaches without a
/// preceding geometry pass) over a never-prepared SegmentedControl trips the
/// loud guard: its `paint` reads the prepared band cache, which is empty, so
/// [`openapp_widget::assert_geometry_prepared`] panics in debug. The
/// `debug_assertions` gate matches the guard's own gate (release builds do not
/// panic — production never reaches this path).
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "geometry queried before preparation")]
fn raw_paint_of_an_unprepared_widget_trips_the_loud_guard() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sc = segmented_control(Signal::new(0u8))
                .segment(0u8, "A")
                .segment(1u8, "B");
            let mut painter = MockPainter::new();
            let arena = WidgetArena::new();
            // Fixture id: inert MockPainter probe id — never registered
            // with nor resolved against a live arena (dev-dependency test only).
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &openapp_style::Theme::light(),
                1.0,
                widget_id,
                &arena,
            );
            // No `prepare_geometry` / testkit prepare ran → the band cache is
            // empty → this paint is LOUD (panics in debug).
            sc.paint(&mut ctx, strip());
        });
    });
}

/// The testkit's `paint_into_mock` prepares interaction geometry first (the
/// mounted-runtime ordering), so the SAME control paints without tripping the
/// guard — and a real track fill reaches the painter.
#[test]
fn the_testkit_paint_helper_prepares_first_so_it_does_not_trip_the_guard() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sc = segmented_control(Signal::new(0u8))
                .segment(0u8, "A")
                .segment(1u8, "B");
            let mock = common::paint_into_mock(&sc, strip());
            assert!(
                mock.calls
                    .iter()
                    .any(|c| matches!(c, PaintCall::FillRrect { .. })),
                "the prepared SegmentedControl must paint its track (a rounded-rect \
                 fill) — the testkit prepare path must NOT trip the loud guard"
            );
        });
    });
}
