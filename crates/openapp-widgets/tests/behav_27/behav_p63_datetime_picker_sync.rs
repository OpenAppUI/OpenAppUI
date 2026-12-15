//! **Phase 6.3 hardening — `DateTimePicker` bidirectional combined↔halves sync.**
//!
//! Behavioral regression witnesses for three confirmed defects (ledger
//! `DTP-1` / `DTP-2` / `TP-1`) in
//! `crates/openapp-widgets/src/date_time_picker.rs`. Every observable is REAL
//! state — the combined `Signal<DateTime>` read back via `peek()`, or the
//! projected half-signal values the hosted halves render from — NEVER a return
//! value / trace / `NextWake` proxy (AP#15). None of these call `finalize()` /
//! install a reactive queue; they drive the self-managing inline + popup paths,
//! so a green is a green on the real prod mount path (react-gap P0).
//!
//! # DTP-1 (P0 — forward direction, date half via the REAL popup)
//!
//! A real date-half day-click lives in a `CalendarView` popup that writes the
//! projected `date_signal` directly and NEVER re-enters `DateTimePicker::handle`
//! — so the inline `handle`-path recompose only ever observes the TIME half. The
//! fix wires the date half's `on_change` to recompose the WHOLE `DateTime` and
//! write it back into the combined source of truth. The witness mounts the
//! composite as a `WidgetApp` root, clicks the date trigger to mount the real
//! `Popup<CalendarView>`, then drives the production `CalendarView::select_for_test`
//! (the SAME `select` the calendar's pointer arms call — it does NOT route back
//! through `DateTimePicker::handle`) and asserts the COMBINED `sig.peek()` moved
//! its date while PRESERVING the time, and the composite `on_change` fired with
//! the recomposed value. AP#18: neutering the date half's `on_change` bridge
//! re-REDs this.
//!
//! # DTP-2 / TP-1 (P1 — reverse direction, external write → halves)
//!
//! An EXTERNAL caller write to the combined `selected` (a "set to now" / "clear"
//! button, two-way model binding — the documented controlled binding) never
//! propagated to the projected half-signals: the halves froze on the construction
//! seed (DTP-2), and worse, the next single-half edit recomposed from the STALE
//! projections and silently CLOBBERED the externally-set other half (TP-1). The
//! fix reconciles the projected signals from the combined value in `paint()`
//! (`!=`-guarded). The witnesses do an external `sig.set` after construction,
//! `paint`, and assert BOTH halves followed (DTP-2); then edit ONE half and assert
//! the externally-set OTHER half is PRESERVED (TP-1 anti-clobber). AP#18: removing
//! either `*_signal.set(` in `reconcile_projected_from_combined` re-REDs them.
//!
//! # DO NOT delete / `#[ignore]` / weaken. These are RED→GREEN regression gates.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::{CalendarDate, CalendarView, DateTime, DateTimePicker, Time};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A window wide enough to host the date half (≤220) + gap + the time half, with
// vertical room so the date trigger lays out (TRIGGER_HEIGHT = 28).
const WINDOW: Size = Size {
    width: 420.0,
    height: 320.0,
};
const SURFACE_W: f32 = 420.0;
const SURFACE_H: f32 = 32.0;
const WARMUP_FRAMES: u64 = 3;

// ─────────────────────────────────────────────────────────────────────────
// DTP-1 — the date-half popup day-click recomposes the COMBINED signal.
//
// Drives the REAL popup path (mount the composite as a WidgetApp root, click the
// date trigger to mount the Popup<CalendarView>, then drive the production
// CalendarView::select). The select writes the projected date_signal + fires the
// DatePicker's on_change — which the fix bridges into the composite recompose.
// This path NEVER re-enters DateTimePicker::handle, so it can only green via the
// date-half on_change bridge (the exact DTP-1 fix).
//
// AP#18: neutering the date half's `.on_change({...recompose_into...})` bridge in
// `DateTimePicker::new` leaves the combined signal at its seed → this re-REDs.
// ─────────────────────────────────────────────────────────────────────────

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Borrow the topmost mounted popup as a `Popup<CalendarView>` (the date half's
/// calendar), or `None` if the topmost widget is not one.
fn with_calendar_popup<R>(runtime: &Runtime, f: impl FnOnce(&CalendarView) -> R) -> Option<R> {
    let id = runtime.popup_stack_topmost_id()?.widget_id();
    let arena_ref = runtime.arena();
    // phase7.3-popup-arena-migration — resolve the drained content arena node.
    (arena_ref.get(id)? as &dyn std::any::Any).downcast_ref::<Popup>()?;
    // w3-38 — the calendar sits inside the popup's panel, not as its child.
    let body = runtime
        .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(id))
        .first()
        .and_then(|id| arena_ref.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())?;
    Some(f(body))
}

/// A window-local point inside the DATE half's trigger. The composite lays the
/// date half on the LEFT; its `trigger_bounds` is the full allotted left rect, so
/// a point in the upper-left band hits the trigger.
fn date_trigger_point(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dtp = (arena_ref.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<DateTimePicker>()
        .expect("root is a DateTimePicker");
    let r = dtp.date_half_rect_for_test();
    assert!(
        r.size.width > 1.0 && r.size.height > 1.0,
        "date half rect must be populated after warmup paint (got {r:?})"
    );
    Point::new(r.origin.x + 8.0, r.origin.y + r.size.height.min(28.0) * 0.5)
}

#[test]
fn date_popup_day_click_recomposes_combined_signal_via_real_path() {
    on_main(|| {
        let date0 = CalendarDate::from_ymd(2026, 4, 1);
        let time0 = Time::from_hms(9, 30, 0);
        let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));

        // Combined-Signal spy — must receive the recomposed combined value
        // (owner ruling #1: the combined value is STATE on `sig`).
        let (received, _watch) = common::watch_changes(&sig);
        let dtp = || WidgetApp::root(DateTimePicker::new(sig.clone()));

        let app = WidgetApp::new_once(dtp);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = WARMUP_FRAMES;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let root = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .root()
            .expect("root set");

        // PRE: combined signal at the seed; no popup; no on_change.
        assert_eq!(sig.peek(), DateTime::new(date0, time0), "DTP-1 pre: seed");
        assert_eq!(popup_depth(&harness), 0, "DTP-1 pre: no popup");
        openapp_signals::SignalRuntime::flush();
        assert!(received.borrow().is_empty(), "DTP-1 pre: no on_change");

        // Click the DATE trigger → mounts the real Popup<CalendarView>.
        let pos = date_trigger_point(&harness, root);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "DTP-1: clicking the date trigger must mount the calendar popup"
        );

        // Drive the PRODUCTION select path on the hosted CalendarView — the SAME
        // `select` the calendar's pointer arm calls. This writes the projected
        // date_signal directly and does NOT re-enter DateTimePicker::handle, so it
        // can only move the combined signal via the date-half on_change bridge.
        let new_date = CalendarDate::from_ymd(2026, 4, 15);
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| {
                cal.select_for_test(new_date);
            })
            .expect("DTP-1: a Popup<CalendarView> must be mounted to click a day");
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // THE BUG (pre-fix): the combined signal froze on the seed date — only the
        // projected date_signal moved. Post-fix the date-half on_change bridge
        // recomposes the WHOLE DateTime and writes it back.
        let after = sig.peek();
        assert_eq!(
            after.date, new_date,
            "DTP-1: a REAL date-popup day-click MUST move the COMBINED signal's date \
             (the documented source of truth a real app reads). If still {date0:?}, the \
             date-half on_change recompose bridge in DateTimePicker::new was reverted (AP#18)."
        );
        assert_eq!(
            after.time, time0,
            "DTP-1: the date pick MUST PRESERVE the original time (recompose-whole-DT)."
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            received.borrow().last().copied(),
            Some(DateTime::new(new_date, time0)),
            "DTP-1: the composite on_change MUST fire with the recomposed (new_date, ORIGINAL_time)."
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            received.borrow().len(),
            1,
            "DTP-1: the date pick fires the composite on_change EXACTLY once."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Shared: mount a DateTimePicker as a plain Runtime root + paint once. Returns
// the runtime + the mock painter so a witness can repaint after an external set.
// (Mirrors the `live_scroll_over_time_half...` setup in the sibling witness.)
// ─────────────────────────────────────────────────────────────────────────
fn mount_root(sig: Signal<DateTime>) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(63052).unwrap()));
    let dtp = runtime.scope_run(|| DateTimePicker::new(sig));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(dtp));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = openapp_paint::test_support::mock::MockPainter::new();
    runtime.paint(&mut mock);
    (runtime, id)
}

fn dtp_ref(runtime: &Runtime, id: WidgetId) -> std::cell::Ref<'_, DateTimePicker> {
    // p7-3-01b: project the shared arena guard onto the concrete widget.
    std::cell::Ref::map(runtime.arena(), |a| {
        (a.get(id).expect("root present") as &dyn std::any::Any)
            .downcast_ref::<DateTimePicker>()
            .expect("root is a DateTimePicker")
    })
}

fn repaint(runtime: &mut Runtime) {
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = openapp_paint::test_support::mock::MockPainter::new();
    runtime.paint(&mut mock);
}

// ─────────────────────────────────────────────────────────────────────────
// DTP-2 — an EXTERNAL write to the combined signal propagates DOWN to BOTH
// projected half-signals (the halves render the new value, not the frozen seed).
//
// AP#18: removing the `date_signal.set(`/`time_signal.set(` reconcile in
// `reconcile_projected_from_combined` (called from paint()) re-REDs this.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn external_combined_write_propagates_to_both_projected_halves() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let (mut runtime, id) = mount_root(sig.clone());

            // PRE: the halves render the seed.
            {
                let dtp = dtp_ref(&runtime, id);
                assert_eq!(
                    dtp.date_half_value_for_test(),
                    date0,
                    "DTP-2 pre: date half = seed"
                );
                assert_eq!(
                    dtp.time_half_value_for_test(),
                    time0,
                    "DTP-2 pre: time half = seed"
                );
            }

            // EXTERNAL write to the combined source of truth (the documented
            // controlled binding — e.g. a "set to now" button / model push).
            let new_date = CalendarDate::from_ymd(2030, 1, 1);
            let new_time = Time::from_hms(23, 59, 0);
            sig.set(DateTime::new(new_date, new_time));

            // A frame happens (the external set dirties the composite → repaint),
            // which is the production reconcile site.
            repaint(&mut runtime);

            // THE BUG (pre-fix): the halves stayed on the construction seed.
            let dtp = dtp_ref(&runtime, id);
            assert_eq!(
                dtp.date_half_value_for_test(),
                new_date,
                "DTP-2: an external combined write MUST propagate to the DATE half \
                 (it renders from the projected date_signal). If still {date0:?}, the \
                 paint() reconcile (date_signal.set) was reverted (AP#18)."
            );
            assert_eq!(
                dtp.time_half_value_for_test(),
                new_time,
                "DTP-2: an external combined write MUST propagate to the TIME half. \
                 If still {time0:?}, the paint() reconcile (time_signal.set) was reverted (AP#18)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// TP-1 — anti-clobber: after an external combined write, editing ONE half must
// recompose from the FRESH (reconciled) other half, NOT the stale construction
// seed (which silently clobbered the external write to the un-edited half).
//
// AP#18: removing the reconcile (so recompose reads stale projections) re-REDs
// the preserved-field assertion.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn half_edit_after_external_write_does_not_clobber_other_half() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed (2026-04-15, 09:30). Externally move BOTH fields, then edit only
            // the TIME half and prove the externally-set DATE survives.
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let (mut runtime, id) = mount_root(sig.clone());

            // EXTERNAL write: move the date far from the seed.
            let ext_date = CalendarDate::from_ymd(2030, 12, 25);
            let ext_time = Time::from_hms(8, 0, 0);
            sig.set(DateTime::new(ext_date, ext_time));
            // Production reconcile frame.
            repaint(&mut runtime);

            // Now edit ONLY the time half (through the real recompose path).
            let edited_time = Time::from_hms(8, 1, 0);
            {
                let dtp = dtp_ref(&runtime, id);
                dtp.commit_time_for_test(edited_time);
            }

            // THE BUG (pre-fix): recompose read the STALE projected date (the
            // construction seed 2026-04-15) and wrote it back, CLOBBERING the
            // externally-set 2030-12-25. Post-fix the reconcile refreshed the date
            // projection first, so the external date survives.
            let after = sig.peek();
            assert_eq!(
                after.date, ext_date,
                "TP-1: editing the time half after an external write MUST PRESERVE the \
                 externally-set date (got {:?}, want {ext_date:?}). A revert of the paint() \
                 reconcile makes recompose read the stale seed and clobber it (AP#18).",
                after.date
            );
            assert_eq!(
                after.time, edited_time,
                "TP-1: the time-half edit must still apply."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A field binding reads the parent immediately, and selecting its current
// value preserves the combined state.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn equal_half_binding_write_preserves_combined_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let (runtime, id) = mount_root(sig.clone());
            let dtp = dtp_ref(&runtime, id);

            // Both bindings read the same canonical parent immediately.
            assert_eq!(dtp.date_half_value_for_test(), date0);
            assert_eq!(dtp.time_half_value_for_test(), time0);
            assert_eq!(
                sig.peek(),
                DateTime::new(date0, time0),
                "reading the field bindings must not move the combined signal"
            );

            // A half-edit equal to the current field preserves the whole value.
            dtp.commit_time_for_test(time0);
            assert_eq!(sig.peek(), DateTime::new(date0, time0));
        });
    });
}

// Keep the Rect import in use (geometry helpers may vary); no assertion weakened.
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

#[allow(dead_code)]
fn _cell_in_use() -> Cell<u8> {
    Cell::new(0)
}
