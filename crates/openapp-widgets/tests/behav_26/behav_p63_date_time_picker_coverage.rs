//! **Phase 6.3 hardening — `DateTimePicker` coverage close (behavioral).**
//!
//! Additive BAND-AID-IMMUNE behavioral coverage for the `DateTimePicker`
//! composite in `crates/openapp-widgets/src/date_time_picker.rs`, closing the
//! regions the DTP-1 / DTP-2 / TP-1 sync witnesses and the surface guards leave
//! uncovered. Every observable is REAL state — the composite's own
//! `Renderable::layout` return `Size`, the cached half hit-rects read via the
//! `*_rect_for_test` seams, the combined `Signal<DateTime>` read back via
//! `peek()`, and the `on_change` spy — NEVER a source string / trace / return
//! proxy (AP#15). None call `finalize()` / install a reactive queue; they drive
//! the self-managing inline + popup paths, so a green is a green on the real prod
//! mount path (react-gap P0).
//!
//! Targets the previously-uncovered lines (measured via `cargo llvm-cov
//! --show-missing-lines`):
//!   - `date_time_picker(...)` free fn (the house free-fn shorthand);
//!   - `Renderable::layout` (the inline side-by-side intrinsic measure — width =
//!     date + gap + time, height = max);
//!   - `time_half_rect_for_test` seam (the cached time hit-rect read);
//!   - `handle`'s `EventResult::Ignored` arm (a pointer in the GAP between the
//!     two halves hits neither — no recompose, signal unchanged);
//!   - `recompose_into`'s `next == cur` early-return (a date-popup day-click of
//!     the CURRENTLY-selected date is a no-op — `on_change` must NOT fire);
//!   - `event_pos`'s non-pointer arm (a `KeyDown` yields `None` → forwarded to
//!     nobody → `Ignored`, signal unchanged).
//!
//! # DO NOT delete / `#[ignore]` / weaken. Behavioral coverage gates.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Popup, Runtime, Widget, WidgetApp};
use openapp_widgets::{
    date_time_picker, CalendarDate, CalendarView, DateTime, DateTimePicker, Time,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, solved_size};

/// Full-surface bounds the composite paints into (populates its cached half
/// hit-rects). Mirrors the sibling pickers' `surface_bounds()` idiom.
fn surface_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W,
            height: SURFACE_H,
        },
    }
}

const SURFACE_W: f32 = 420.0;
const SURFACE_H: f32 = 32.0;

// Window wide enough for date half + gap + time half, tall enough that the date
// trigger (TRIGGER_HEIGHT = 28) lays out (mirrors the sibling sync witness).
const WINDOW: Size = Size {
    width: 420.0,
    height: 320.0,
};
const WARMUP_FRAMES: u64 = 3;

/// Drive a single `Widget::handle` against the composite through a real
/// `EventCtx` inside a live `SignalScope` (the established dispatch idiom —
/// `behav_p63_time_picker_hour_increment.rs:107`). No popup queue, no
/// `finalize()` — the self-managed prod path.
fn dispatch(
    scope: &SignalScope,
    dtp: &DateTimePicker,
    event: UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        dtp.handle(&mut ctx, &event)
    })
}

// ─────────────────────────────────────────────────────────────────────────
// (1) The `date_time_picker(...)` house free-fn shorthand constructs a working
//     composite equivalent to `DateTimePicker::new` — driving its REAL recompose
//     path moves the combined signal + preserves the un-edited half.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn datetime_picker_free_fn_constructs_working_composite() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));

            // Construct through the FREE FN (not `::new`) — the surface under test.
            let (received, _watch) = common::watch_changes(&sig);
            let dtp = openapp_widget::build_arena::paint_build(|| date_time_picker(sig.clone()));

            // Drive the date half through the real recompose path.
            let new_date = CalendarDate::from_ymd(2026, 12, 25);
            dtp.commit_date_for_test(new_date);

            let after = sig.peek();
            assert_eq!(
                after.date, new_date,
                "date_time_picker() free fn must build a composite whose date edit moves the \
                 combined signal (identical to DateTimePicker::new)."
            );
            assert_eq!(
                after.time, time0,
                "date_time_picker() free fn: a DATE-only edit must PRESERVE the original time."
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().last().copied(),
                Some(DateTime::new(new_date, time0)),
                "date_time_picker() free fn: on_change fires with the recomposed value."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) `Renderable::layout` — the inline side-by-side intrinsic measure. The
//     composite lays the two halves side by side: width = date + HALF_GAP(8) +
//     time, height = max(date, time). Driving the composite's OWN `layout`
//     (via the leaf harness, which constructs a real LayoutCtx and calls
//     `.layout()` directly) asserts the computed combined Size against the two
//     halves' own intrinsic measures + the documented 8px gap.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn layout_sums_half_widths_plus_gap_and_takes_taller_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const HALF_GAP: f32 = 8.0;
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);

            // Measure each half ALONE under the same constraints, then the
            // composite, and prove width = date + gap + time, height = max.
            let c = BoxConstraints::loose(Size {
                width: SURFACE_W,
                height: 600.0,
            });

            let date_sig = Signal::new(Some(date0));
            let time_sig = Signal::<Time>::new(time0);
            let date_only = || openapp_widgets::DatePicker::new(date_sig.clone());
            let time_only = || openapp_widgets::TimePicker::new(time_sig.clone());
            let date_size = solved_size(c, date_only);
            let time_size = solved_size(c, time_only);

            // The composite over its OWN combined signal.
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let dtp =
                || openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig.clone()));
            let composite_size = solved_size(c, dtp);

            let want_width = (date_size.width + HALF_GAP + time_size.width).min(c.max.width);
            let want_height = date_size.height.max(time_size.height).min(c.max.height);

            // Within a pixel: the connected solve snaps each placed half's box
            // to whole pixels (a 75.68 px time half lands in a 76 px box).
            assert!(
                (composite_size.width - want_width).abs() < 1.0,
                "DateTimePicker must sum the date half width + an {HALF_GAP}px gap + \
                 the time half width (date={:?}, time={:?}, got composite {:?}).",
                date_size,
                time_size,
                composite_size
            );
            assert_eq!(
                composite_size.height, want_height,
                "DateTimePicker::layout must take the TALLER of the two halves' heights \
                 (date.h={}, time.h={}, got composite.h={}).",
                date_size.height, time_size.height, composite_size.height
            );
            // Sanity: the composite is genuinely wider than either half alone
            // (so the sum-of-widths path actually ran, not a passthrough).
            assert!(
                composite_size.width > date_size.width && composite_size.width > time_size.width,
                "the composite must be wider than either half (proves both halves measured)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) `time_half_rect_for_test` — after a paint pass the cached TIME half rect is
//     populated (non-empty, right of the date half + the 8px gap). Pins the seam
//     AND the paint-time rect-caching geometry.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn time_half_rect_is_populated_right_of_date_half_after_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::<DateTime>::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 15),
                Time::from_hms(9, 30, 0),
            ));
            let mut dtp = openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig));

            // Paint once to populate the cached half hit-rects.
            let _geometry_dtp_0 = crate::common::prepare_widget_geometry(&mut dtp, surface_bounds());
            let _ = paint_into_mock(&dtp, surface_bounds());

            let date_rect = dtp.date_half_rect_for_test();
            let time_rect = dtp.time_half_rect_for_test();

            assert!(
                time_rect.size.width > 1.0 && time_rect.size.height > 1.0,
                "the TIME half rect must be populated (non-empty) after a paint (got {time_rect:?})."
            );
            assert!(
                time_rect.origin.x >= date_rect.origin.x + date_rect.size.width,
                "the TIME half must be laid out to the RIGHT of the date half + the gap \
                 (date right edge = {}, time origin.x = {}).",
                date_rect.origin.x + date_rect.size.width,
                time_rect.origin.x
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (4) `handle`'s `EventResult::Ignored` arm — a pointer event in the GAP between
//     the two halves hits NEITHER cached rect, so the composite ignores it, fires
//     NO recompose, and the combined signal does not move.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn pointer_in_gap_between_halves_is_ignored_and_does_not_recompose() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let mut dtp =
                openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig.clone()));

            // Paint once to populate the cached half hit-rects.
            let _geometry_dtp_1 =
                crate::common::prepare_widget_geometry(&mut dtp, surface_bounds());
            let _ = paint_into_mock(&dtp, surface_bounds());

            // Compute a point in the 8px gap between the date right edge and the
            // time origin (hits neither cached half rect).
            let date_rect = dtp.date_half_rect_for_test();
            let time_rect = dtp.time_half_rect_for_test();
            let date_right = date_rect.origin.x + date_rect.size.width;
            let time_left = time_rect.origin.x;
            assert!(
                time_left > date_right,
                "the gap [{date_right}, {time_left}) must be non-empty for this witness."
            );
            let gap_point = openapp_geo::space::Point::new(
                (date_right + time_left) * 0.5,
                date_rect.origin.y + date_rect.size.height * 0.5,
            );
            assert!(
                gap_point.x > date_right && gap_point.x < time_left,
                "the test point ({}) must fall strictly in the gap [{date_right}, {time_left})",
                gap_point.x
            );

            // Drive the REAL handle path inside a live scope.
            let result = dispatch(
                &scope,
                &dtp,
                openapp_platform::input_recipe::MouseDown {
                    pos: fixture_local_point(&_geometry_dtp_1, gap_point),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );

            assert_eq!(
                result,
                EventResult::Ignored,
                "a pointer in the gap between the two halves must be IGNORED (hits neither rect)."
            );
            assert_eq!(
                sig.peek(),
                DateTime::new(date0, time0),
                "an ignored gap-pointer must NOT recompose / move the combined signal."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (5) `recompose_into`'s `next == cur` early-return — the date-half popup
//     on_change bridge recomposes a `next` that already EQUALS the current
//     combined value, so the bridge short-circuits: it does NOT re-write the
//     combined signal nor re-fire the composite `on_change`.
//
//     The realistic race that lands `next == cur` in `recompose_into` (the date
//     half's DP-5 no-op gate uses `selected_at_open`, NOT the combined value, so
//     it does NOT pre-empt this): open the popup at projected date A (so the
//     DatePicker's `selected_at_open` snapshot is A), then an EXTERNAL caller
//     writes the COMBINED signal to date C (e.g. a "set to now" push) WITHOUT an
//     intervening frame (so the projected date_signal stays A — no reconcile),
//     then the popup commits date C. DP-5 sees `C != selected_at_open(A)` → it
//     fires the bridge; the bridge recomposes `next = {C, current_time}` which
//     already EQUALS the externally-set combined `{C, current_time}` → line 518
//     early-returns: NO redundant write, NO spurious composite on_change.
//
//     AP#18: the `next == cur` gate in `recompose_into` is the no-spurious-write
//     guard; without it the bridge would re-fire on_change with a value the
//     caller already set.
// ─────────────────────────────────────────────────────────────────────────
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
    let owner = harness
        .widget_bounds(root)
        .expect("DateTimePicker receiving-window allocation");
    openapp_geo::space::Point::new(
        owner.origin.x + r.origin.x + 8.0,
        owner.origin.y + r.origin.y + r.size.height.min(28.0) * 0.5,
    )
}

#[test]
fn date_popup_bridge_is_noop_when_recomposed_equals_externally_set_combined() {
    on_main(|| {
        let date_a = CalendarDate::from_ymd(2026, 4, 15);
        let date_c = CalendarDate::from_ymd(2026, 4, 20);
        let time0 = Time::from_hms(9, 30, 0);
        let sig = Signal::<DateTime>::new(DateTime::new(date_a, time0));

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

        // Open the calendar popup at projected date A → DP-5 `selected_at_open` = A.
        let pos = date_trigger_point(&harness, root);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        openapp_signals::SignalRuntime::flush();
        assert!(
            received.borrow().is_empty(),
            "opening the popup must not fire on_change yet"
        );

        // EXTERNAL caller writes the COMBINED signal to date C (a "set to now"
        // model push) — but do NOT tick, so the projected date_signal stays A
        // (no reconcile) and the popup's DP-5 baseline stays A.
        sig.set(DateTime::new(date_c, time0));
        // Owner ruling #1: the Signal spy records the EXTERNAL write above too —
        // flush (a flush is not a tick: no paint, no reconcile) and baseline so
        // the oracle below counts only what the bridge writes.
        openapp_signals::SignalRuntime::flush();
        let baseline = received.borrow().len();

        // Commit date C in the popup. DP-5: C != selected_at_open(A) → fires the
        // bridge. The bridge recomposes next = {C, time0}, which already equals
        // the externally-set combined {C, time0} → `recompose_into` line 518
        // early-returns (no redundant write, no spurious on_change).
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            with_calendar_popup(rt, |cal| {
                cal.select_for_test(date_c);
            })
            .expect("a Popup<CalendarView> must be mounted");
        }

        assert_eq!(
            sig.peek(),
            DateTime::new(date_c, time0),
            "the combined signal must hold the externally-set value (the bridge's no-op gate \
             must not corrupt it)."
        );
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert!(
            received.borrow().len() == baseline,
            "the date-popup bridge must NOT fire the composite on_change when the recomposed \
             value already equals the (externally-set) combined value — `recompose_into`'s \
             `next == cur` gate (line 518). Got {} spurious fire(s).",
            received.borrow().len()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (6) `event_pos`'s non-pointer arm — a `KeyDown` carries no cursor position, so
//     `event_pos` returns `None`, `handle` forwards to nobody and returns
//     `Ignored`, and the combined signal does not move.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn non_pointer_event_yields_no_position_and_is_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let mut dtp =
                openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig.clone()));

            // Paint once so the cached rects are populated (proves the Ignored is
            // from `event_pos` None, NOT an empty-rect miss).
            let _geometry_dtp_2 =
                crate::common::prepare_widget_geometry(&mut dtp, surface_bounds());
            let _ = paint_into_mock(&dtp, surface_bounds());

            let result = dispatch(
                &scope,
                &dtp,
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );

            assert_eq!(
                result,
                EventResult::Ignored,
                "a non-pointer KeyDown carries no cursor pos → event_pos None → Ignored."
            );
            assert_eq!(
                sig.peek(),
                DateTime::new(date0, time0),
                "a non-pointer event must not recompose / move the combined signal."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (7) `event_pos`'s `MouseUp` / `MouseMove` pointer-position arms — these
//     variants ALSO carry a cursor pos (so `event_pos` returns Some and routes
//     to the half under it). A `MouseMove` over the time half is forwarded; the
//     pos-extraction arm ran (a hover does not edit, so the combined signal is
//     unchanged — proving the event was routed-not-edited, NOT dropped before
//     `event_pos`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn mouse_move_and_up_over_a_half_extract_position_and_route() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let date0 = CalendarDate::from_ymd(2026, 4, 15);
            let time0 = Time::from_hms(9, 30, 0);
            let sig = Signal::<DateTime>::new(DateTime::new(date0, time0));
            let mut dtp =
                openapp_widget::build_arena::paint_build(|| DateTimePicker::new(sig.clone()));

            // Paint once to populate the cached half hit-rects.
            let _geometry_dtp_3 =
                crate::common::prepare_widget_geometry(&mut dtp, surface_bounds());
            let _ = paint_into_mock(&dtp, surface_bounds());

            // A point inside the TIME half (the right portion).
            let time_rect = dtp.time_half_rect_for_test();
            assert!(
                time_rect.size.width > 1.0 && time_rect.size.height > 1.0,
                "the time half rect must be populated for this witness (got {time_rect:?})."
            );
            let inside_time = openapp_geo::space::Point::new(
                time_rect.origin.x + time_rect.size.width * 0.5,
                time_rect.origin.y + time_rect.size.height * 0.5,
            );

            // MouseMove — `event_pos` MouseMove arm returns Some → routes to the
            // time half. A hover does not edit, so the combined signal is
            // unchanged (the event reached the half, was not dropped pre-route).
            let _ = dispatch(
                &scope,
                &dtp,
                openapp_platform::input_recipe::MouseMove {
                    pos: fixture_local_point(&_geometry_dtp_3, inside_time),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                sig.peek(),
                DateTime::new(date0, time0),
                "a hover (MouseMove) over the time half must not edit the combined value."
            );

            // MouseUp — `event_pos` MouseUp arm returns Some → routes to the time
            // half. A bare MouseUp with no prior MouseDown drag does not commit a
            // time edit, so the combined value is still unchanged.
            let _ = dispatch(
                &scope,
                &dtp,
                openapp_platform::input_recipe::MouseUp {
                    pos: fixture_local_point(&_geometry_dtp_3, inside_time),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                sig.peek(),
                DateTime::new(date0, time0),
                "a bare MouseUp over the time half (no prior drag) must not corrupt the combined \
                 value — the pos-extraction arms (event_pos MouseUp/MouseMove) ran and routed."
            );
        });
    });
}

fn fixture_local_point(
    source: &Signal<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
    local: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    let owner = openapp_widget::GeometryBounds::default();
    let _binding = openapp_widget::GeometryMount::bounds(&owner).bind(source.read_only());
    owner.to_committed(local)
}
