//! DateTimePicker half edits update one canonical signal, preserve the latest
//! sibling field, and publish changes through normal signal observation.
//! These runtime assertions replace the old source-string probes: a binding
//! need not spell a particular setter inside the composite to satisfy ownership.

#![forbid(unsafe_code)]

/// A real half edit updates the parent immediately, publishes once to its
/// observer, and selecting the same value again publishes nothing.
#[test]
fn datetime_picker_writes_recomposed_dt_back_to_selected_signal() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let date = CalendarDate::from_ymd(2026, 4, 15);
            let time = Time::from_hms(9, 30, 0);
            let selected = Signal::new(DateTime::new(date, time));
            let picker = DateTimePicker::new(selected.clone());
            let calls = std::rc::Rc::new(std::cell::Cell::new(0));
            let observed = openapp_signals::derived({
                let selected = selected.clone();
                let calls = calls.clone();
                move || {
                    calls.set(calls.get() + 1);
                    selected.get().date.day
                }
            });
            assert_eq!(observed.get(), 15);
            let baseline = calls.get();
            let next_date = CalendarDate::from_ymd(2026, 4, 16);
            picker.commit_date_for_test(next_date);
            assert_eq!(selected.peek(), DateTime::new(next_date, time));
            openapp_signals::SignalRuntime::settle_derived();
            assert_eq!(observed.get(), 16);
            assert_eq!(calls.get(), baseline + 1);
            picker.commit_date_for_test(next_date);
            openapp_signals::SignalRuntime::settle_derived();
            assert_eq!(calls.get(), baseline + 1);
        });
    });
}

/// Each half edit preserves its sibling from the latest canonical state,
/// including an external write that has not been settled or painted.
#[test]
fn datetime_picker_recomposes_whole_dt_from_both_halves() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        runtime.scope_run(|| {
            let selected = Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 15),
                Time::from_hms(9, 30, 0),
            ));
            let picker = DateTimePicker::new(selected.clone());
            let external = DateTime::new(
                CalendarDate::from_ymd(2030, 12, 25),
                Time::from_hms(22, 50, 0),
            );
            selected.set(external);
            let time = Time::from_hms(3, 4, 5);
            picker.commit_time_for_test(time);
            assert_eq!(selected.peek(), DateTime::new(external.date, time));
            let date = CalendarDate::from_ymd(2040, 2, 3);
            picker.commit_date_for_test(date);
            assert_eq!(selected.peek(), DateTime::new(date, time));
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// LIVE BEHAVIORAL (the EXECUTION-MAKER deliverable per the HANDOFF banner) —
//   the combined `Signal<DateTime>` is the SINGLE source of truth, read back
//   via `sig.peek()` (NOT a return value, NOT a trace, NOT a `NextWake` proxy).
//   These compile NOW that the `DateTime` type + `DateTimePicker` symbols exist
//   (the sibling p63-01/03/04 cards landed the halves). They drive the REAL
//   self-managing path — NO `finalize()` / NO reactive queue — so a green is a
//   green on the prod mount path (react-gap P0).
// ─────────────────────────────────────────────────────────────────────────

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{CalendarDate, DateTime, DateTimePicker, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface wide enough to comfortably host the date half (≈220) + gap + the
// time half (≈172): the date half clamps to [120, 220], so 420 leaves the time
// half a generous segment band.
const SURFACE_W: f32 = 420.0;
const SURFACE_H: f32 = 32.0;

/// The recomposed-DT preservation behavior, driven through the composite's REAL
/// recompose path: each half's edit writes its OWN projected signal, then the
/// composite recomposes the WHOLE combined value from BOTH projected halves and
/// writes it back into the single source-of-truth `Signal<DateTime>` — so a
/// date-only edit PRESERVES the original time and a time-only edit preserves the
/// date. The observable is `sig.peek()` read back (the combined value), plus the
/// `on_change` spy receiving the recomposed `DateTime`.
///
/// AP#18 revert-replay: deleting `self.selected.set(next)` in
/// `DateTimePicker::recompose_and_write` leaves `sig` at its seed → BOTH
/// preservation asserts fire RED; deleting the time-half's projected-signal read
/// in the recompose (so the time component is not carried) clobbers the time on
/// a date edit → the `(new_date, ORIGINAL_time)` assert fires RED.
#[test]
fn live_recompose_preserves_unedited_half_and_writes_combined_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed (date0, time0) = (2026-04-15, 09:30:00).
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));

            // Signal spy — records every recomposed DateTime written back
            // (owner ruling #1: the combined value is STATE; one entry per
            // flush in which it was written).
            let (received, _watch) = common::watch_changes(&sig);
            let dtp = openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig.clone()));

            // ── Drive the DATE half to a NEW date (2026-12-25) through the REAL
            // recompose path. The original TIME must be PRESERVED.
            let new_date = CalendarDate::from_ymd(2026, 12, 25);
            dtp.commit_date_for_test(new_date);

            let after_date = sig.peek();
            assert_eq!(
                after_date.date, new_date,
                "p63-05 LIVE: the date half edit must move the combined signal's date."
            );
            assert_eq!(
                after_date.time, time0,
                "p63-05 LIVE: a DATE-only edit must PRESERVE the original time \
                 (got {:?}, want {time0:?}). This is the recompose-whole-DT discipline — \
                 the composite reassembles the WHOLE value from BOTH halves.",
                after_date.time
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().last().copied(),
                Some(DateTime::new(new_date, time0)),
                "p63-05 LIVE: on_change must fire with the recomposed (new_date, ORIGINAL_time)."
            );

            // ── Drive the TIME half to a NEW time (18:45:00). The date from the
            // previous step must be PRESERVED.
            let new_time = Time::from_hms(18, 45, 0);
            dtp.commit_time_for_test(new_time);

            let after_time = sig.peek();
            assert_eq!(
                after_time.time, new_time,
                "p63-05 LIVE: the time half edit must move the combined signal's time."
            );
            assert_eq!(
                after_time.date, new_date,
                "p63-05 LIVE: a TIME-only edit must PRESERVE the date from the prior step \
                 (got {:?}, want {new_date:?}).",
                after_time.date
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().last().copied(),
                Some(DateTime::new(new_date, new_time)),
                "p63-05 LIVE: on_change must fire with the recomposed (new_date, NEW_time)."
            );
        });
    });
}

/// The SAME recompose observable, but driven through the composite's FULL
/// self-managing `handle` path (mount as a `Runtime` root, paint to populate the
/// cached half-rects, then dispatch a real `Scroll` over the TIME half). This
/// proves the recompose fires from the genuine event-dispatch path — NOT only
/// the `*_for_test` seam — with NO `finalize()` (the self-managing inline path).
#[test]
fn live_scroll_over_time_half_recomposes_and_preserves_date() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(10, 0, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            // Mount as the runtime root + paint once so the composite caches its
            // two half-rects AND the time half caches its own segment rects.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9305).unwrap()));
            let dtp = runtime.scope_run(|| DateTimePicker::new(sig.clone()));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(dtp));
            runtime.set_root(id);
            runtime.layout(Size {
                width: SURFACE_W,
                height: SURFACE_H,
            });
            let mut mock = openapp_paint::test_support::mock::MockPainter::new();
            runtime.paint(&mut mock);

            // The time half occupies the right portion (date half clamps to
            // ≤220 + an 8px gap). Scroll over the LEFT quarter of the right half
            // = the hour segment. Compute a point comfortably inside it.
            let time_x = 220.0 + 8.0 + (SURFACE_W - 228.0) * 0.20;
            let scroll_at = Point::new(time_x, SURFACE_H * 0.5);
            let _ = runtime.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: scroll_at,
                delta_x: 0.0,
                delta_y: 1.0, // "up" = +1 hour tick (wraps via rem_euclid)
                modifiers: Modifiers::NONE,
            });
            openapp_signals::SignalRuntime::flush();

            let after = sig.peek();
            assert_eq!(
                after.date, date0,
                "p63-05 LIVE handle-path: a TIME scroll must PRESERVE the date \
                 (got {:?}, want {date0:?}).",
                after.date
            );
            assert_eq!(
                after.time.hour, 11,
                "p63-05 LIVE handle-path: a +1 hour scroll over the time half must \
                 tick the combined signal's hour 10 → 11 (got {}). This is the real \
                 dispatch path recomposing the combined value — NO finalize().",
                after.time.hour
            );
            // The minute/second of the original time are untouched by an hour tick.
            assert_eq!(
                (after.time.minute, after.time.second),
                (time0.minute, time0.second),
                "p63-05 LIVE handle-path: the hour tick must not disturb minute/second."
            );
        });
    });
}

// Keep the harness `Rect` import in use even if the scroll test's geometry is
// adjusted; silences an unused-import lint without weakening any assertion.
#[allow(dead_code)]
fn _rect_in_use() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 0.0,
            height: 0.0,
        },
    }
}
