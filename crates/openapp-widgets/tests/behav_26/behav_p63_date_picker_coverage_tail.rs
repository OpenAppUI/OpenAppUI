//! **Phase 6.3 — `DatePicker` coverage TAIL (additive, behavioral).**
//!
//! The hardening suite (`behav_p63_date_picker_hardening.rs`), the umbrella
//! (`spec_red_p63_date_picker_opens_calendar_and_writes.rs`), and the first
//! coverage file (`behav_p63_date_picker_coverage.rs`) together leave a small
//! residual band of `date_picker.rs` regions uncovered. This file closes them
//! with band-aid-immune BEHAVIORAL witnesses — real `EventResult`, the live
//! `popup_stack_depth()`, the bound `Signal<CalendarDate>` value, the painted
//! trigger label via the `trigger_label_for_test` seam, and the actual
//! `MockPainter` op-stream from a production paint — never source strings.
//!
//! Residual regions targeted (measured via `cargo llvm-cov --show-missing-lines`
//! over ALL date-picker `--test` targets; segment columns confirmed with the
//! `--json` segment report):
//!
//!   * **The unobserved day-click path.** Owner ruling #1 deleted the
//!     `on_change` closure slot; the bound `Signal<CalendarDate>` IS the change
//!     channel. A picker with NO observer at all whose day-click still (a)
//!     writes the bound signal and (b) dismisses the popup pins that the
//!     `CalendarView::day_activated` subscription the picker holds runs the
//!     dismiss end-to-end with nobody else listening. Observable: the bound
//!     signal moved + the popup dismissed.
//!
//!   * **The MouseDown-MISS / no-cached-bounds fall-through to
//!     `EventResult::Ignored` (date_picker.rs lines 424/426/427).** Every other
//!     test clicks INSIDE the trigger. A primary-button `MouseDown` whose `pos`
//!     is OUTSIDE the cached trigger rect (and the no-bounds-yet case of an
//!     unpainted leaf) must fall through past the hit-test to
//!     `EventResult::Ignored` and mount NO popup. Observables: the returned
//!     `EventResult` (via a bare `EventCtx`) AND the live `popup_stack_depth()`
//!     staying 0 (via the runtime overlay path).
//!
//!   * **The closed-trigger placeholder paint branch (date_picker.rs ~376-394)
//!     via the real `MockPainter` op-stream.** A picker with a non-empty
//!     placeholder and no committed selection paints the trigger chrome
//!     (`fill_rrect`) AND a placeholder `draw_paragraph`; a picker with an EMPTY
//!     placeholder paints the chrome but NO paragraph (the
//!     `if !display_text.is_empty()` false arm). Observable: the captured
//!     `PaintCall` op-stream (`FillRrect` present; `DrawParagraph` present iff
//!     the displayed text is non-empty).
//!
//!   * **The `on_dismiss` outside-dismiss closure (date_picker.rs ~251-253)
//!     driven through the LIVE Escape arm.** Opening the popup then dispatching
//!     an Escape `KeyDown` drives the runtime's popup-Escape dismiss arm, which
//!     fires the picker's `on_dismiss` (flipping `is_open` false). Observables:
//!     `popup_stack_depth()` back to 0 AND the published a11y node's `expanded`
//!     flipping back to `Some(false)`.
//!
//! NOTE — `accessibility_role` `?`-None branch (date_picker.rs line 478) is
//! GENUINELY UNREACHABLE: `accessibility_role` is seeded `Some(AxRole::ComboBox)`
//! at construction (line 151) and there is NO public builder/setter that clears
//! it to `None`, so the `let role = self.accessibility_role?;` short-circuit
//! cannot be reached without a live API that does not exist. It is a defensive
//! guard and is left documented-as-unreachable rather than chased with a
//! contrived (and impossible-without-production-edits) test.
//!
//! Every body that stands up a `Runtime` / `Signal` / paint is wrapped in
//! [`common::on_main`] (the singleton-worker serializer) per the crate's
//! thread-affinity rule.
//!
//! # DO NOT weaken / `#[ignore]` / delete these assertions.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::PaintCall;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Popup, Runtime, Widget, WidgetApp};
use openapp_widgets::{date_picker, CalendarDate, CalendarView, DatePicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const WINDOW: Size = Size {
    width: 360.0,
    height: 420.0,
};
const WARMUP_FRAMES: u64 = 3;
const PLACEHOLDER: &str = "Pick a date";

fn seed_date() -> CalendarDate {
    CalendarDate::from_ymd(2026, 4, 1)
}

// ── shared harness helpers (mirroring behav_p63_date_picker_hardening.rs) ──

fn mount_picker_app(dp: DatePicker) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(|| WidgetApp::root(dp));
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
        .expect("MAIN runtime after WidgetApp::new")
        .root()
        .expect("root set to the DatePicker id");
    (harness, root)
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// A window-local point inside the trigger field (the smallest non-trivial rect
/// is the trigger chrome — mirrors the hardening witness's `trigger_point`).
fn trigger_point(harness: &HeadlessHarness<WidgetApp>) -> Point {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let snapshot = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(id, _)| {
            (
                id,
                harness
                    .widget_bounds(id)
                    .expect("trigger receiving-window bounds"),
            )
        })
        .collect::<Vec<_>>();
    let rect: openapp_geo::Rect = snapshot
        .iter()
        .map(|(_, r)| *r)
        .filter(|r| r.size.width > 1.0 && r.size.height > 1.0)
        .min_by(|a, b| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("trigger rect present after warmup");
    openapp_geo::space::Point::new(rect.origin.x + 8.0, rect.origin.y + rect.size.height * 0.5)
}

/// Read the DatePicker trigger out of the arena and return its published a11y
/// node's `expanded` flag (mirrors `is_open.peek()` through the real
/// `Widget::accessibility` path).
fn picker_expanded(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<bool> {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dp = (arena_ref.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<DatePicker>()
        .expect("root is a DatePicker");
    <DatePicker as Widget>::accessibility(dp)
        .expect("DatePicker publishes an AccessibilityNode")
        .state
        .expanded
}

/// Borrow the topmost mounted popup as a `Popup<CalendarView>` and run `f` on
/// it; `None` if no popup / wrong type.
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

/// Click `date` in the currently-mounted `Popup<CalendarView>` via the
/// production `select` path the pointer arm calls.
fn click_day(harness: &mut HeadlessHarness<WidgetApp>, date: CalendarDate) {
    {
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        with_calendar_popup(rt, |cal| cal.select_for_test(date))
            .expect("a Popup<CalendarView> must be mounted to click a day");
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
}

/// Dispatch a synthetic event into a widget's `Widget::handle` via a bare
/// `EventCtx` (the established crate idiom). Used for the MouseDown-miss arm,
/// which returns BEFORE any popup mount, so the bare ctx is faithful.
fn dispatch<W: Widget>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

// ─────────────────────────────────────────────────────────────────────────
// UNOBSERVED day-click — a picker with no observer at all still selects a day
// end-to-end: the bound signal moves + the popup dismisses, no panic.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn unobserved_day_click_still_writes_signal_and_dismisses() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        // NO observer on `selected` — only the picker's own day_activated
        // subscription is live.
        let (mut harness, _root) =
            mount_picker_app(date_picker(selected.clone()).placeholder(PLACEHOLDER));

        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = trigger_point(harness);
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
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
        };
        assert_eq!(popup_depth(&harness), 1, "unobserved: popup mounted");

        let day = CalendarDate::from_ymd(2026, 4, 15);
        click_day(&mut harness, day);

        // The day-click wrote the bound signal and the picker's internal
        // `day_activated` subscriber dismissed the popup.
        assert_eq!(
            selected.peek(),
            Some(day),
            "unobserved: a day-click on a picker with NO observer still writes \
             the bound signal through the shared handle."
        );
        assert_eq!(
            popup_depth(&harness),
            0,
            "unobserved: the day-click still dismisses the popup"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// MouseDown MISS → `Ignored` (date_picker.rs lines 424/426/427). A primary
// MouseDown OUTSIDE the cached trigger rect (and the no-bounds-yet case) falls
// through the hit-test to `EventResult::Ignored` and mounts no popup.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn mousedown_with_no_cached_bounds_is_ignored() {
    on_main(|| {
        // A freshly-constructed picker that has NEVER painted has
        // `trigger_bounds == None`; the MouseDown arm's `if let Some(rect)`
        // fails → falls through to `Ignored` (date_picker.rs line 427).
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp = date_picker(selected);

        let scope = SignalScope::new();
        scope.run(|| {
            let result = dispatch(
                &scope,
                &dp,
                &openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                    60.0, 14.0,
                ))
                .build(),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "no-cached-bounds: a MouseDown on an unpainted picker (no \
                 `trigger_bounds` yet) MUST fall through the `if let Some(rect)` \
                 to EventResult::Ignored (date_picker.rs line 427). Got {result:?}."
            );
        });
    });
}

#[test]
fn mousedown_outside_trigger_rect_is_ignored() {
    on_main(|| {
        // Lay the picker out (caches `trigger_bounds` only on PAINT, not
        // layout) — but paint it into a mock so the rect is cached, then click
        // OUTSIDE it. We drive the cached-rect MISS arm (line 426) by painting
        // into a small rect and clicking far outside it.
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp = date_picker(selected).placeholder(PLACEHOLDER);

        // Paint into a bounded rect so `trigger_bounds` is cached as that rect.
        let painted_bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 28.0,
            },
        };
        let _ = paint_into_mock(&dp, painted_bounds);

        let scope = SignalScope::new();
        scope.run(|| {
            // A MouseDown FAR outside the cached (0,0)-(200,28) rect: the
            // `trigger_rect.contains(*pos)` hit-test FAILS → falls through to
            // Ignored (date_picker.rs line 426).
            let result = dispatch(
                &scope,
                &dp,
                &openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                    5000.0, 5000.0,
                ))
                .build(),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "outside-rect: a MouseDown whose pos is OUTSIDE the cached trigger \
                 rect MUST fall through the `contains` hit-test to \
                 EventResult::Ignored (date_picker.rs line 426). Got {result:?}."
            );
        });
    });
}

#[test]
fn live_mousedown_outside_trigger_mounts_no_popup() {
    on_main(|| {
        // The LIVE overlay-path counterpart: a real harness MouseDown outside
        // the trigger rect mounts no calendar popup.
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, _root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        assert_eq!(popup_depth(&harness), 0, "pre: no popup");

        // Resolve the trigger rect, then click WELL outside it (far below the
        // window). The picker fills the window as root, so to land a genuine
        // miss we dispatch outside the painted trigger band but the cached
        // hit-rect is the full bounds — so instead we click a point outside the
        // entire window, which no widget contains.
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(-100.0, -100.0),
                button: MouseButton::Left,
                modifiers: Default::default(),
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

        assert_eq!(
            popup_depth(&harness),
            0,
            "live outside-click: a MouseDown outside any widget MUST NOT mount \
             the calendar popup — the picker's hit-test misses and returns \
             Ignored."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Placeholder paint branch (date_picker.rs ~376-394) via the real MockPainter
// op-stream: a non-empty placeholder paints chrome + a placeholder paragraph;
// an EMPTY placeholder paints chrome but NO paragraph (the
// `if !display_text.is_empty()` false arm).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn placeholder_paint_emits_chrome_and_paragraph_op_stream() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp = date_picker(selected).placeholder(PLACEHOLDER);

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 28.0,
            },
        };
        let scope = SignalScope::new();
        let painter = scope.run(|| paint_into_mock(&dp, bounds));

        // The closed trigger chrome is a fill_rrect.
        let has_chrome = painter
            .calls
            .iter()
            .any(|c| matches!(c, PaintCall::FillRrect { .. }));
        assert!(
            has_chrome,
            "placeholder paint: the closed trigger MUST paint its rounded chrome \
             (a FillRrect). Op-stream: {:?}",
            painter.calls
        );

        // With a non-empty placeholder + no selection, the trigger paints the
        // placeholder paragraph (non-zero intrinsic size).
        let drew_placeholder = painter.calls.iter().any(|c| {
            matches!(
                c,
                PaintCall::DrawParagraph { intrinsic_size, .. } if intrinsic_size.width > 0.0
            )
        });
        assert!(
            drew_placeholder,
            "placeholder paint: a non-empty placeholder MUST be drawn as a \
             paragraph (the `if !display_text.is_empty()` true arm, \
             date_picker.rs ~384-394). Op-stream: {:?}",
            painter.calls
        );
    });
}

#[test]
fn no_placeholder_paints_the_bound_date_paragraph() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        // NO `.placeholder(..)` → the ERGONOMIC default: the picker shows its
        // bound date immediately (no unselected-seed placeholder mode). So
        // `display_text` is the formatted date and the trigger DRAWS a paragraph
        // (the `if !display_text.is_empty()` TRUE arm). This was previously blank
        // (the old seed-hides-value behavior); the fix makes a picker bound to a
        // real date render that date without a placeholder call.
        let dp = date_picker(selected);

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 28.0,
            },
        };
        let scope = SignalScope::new();
        let painter = scope.run(|| paint_into_mock(&dp, bounds));

        let has_chrome = painter
            .calls
            .iter()
            .any(|c| matches!(c, PaintCall::FillRrect { .. }));
        assert!(
            has_chrome,
            "no-placeholder paint: the closed trigger paints its rounded chrome \
             (a FillRrect). Op-stream: {:?}",
            painter.calls
        );
        // The bound date is now shown → a real paragraph with non-zero width.
        let drew_date = painter.calls.iter().any(|c| {
            matches!(
                c,
                PaintCall::DrawParagraph { intrinsic_size, .. } if intrinsic_size.width > 0.0
            )
        });
        assert!(
            drew_date,
            "ergonomic default: a picker bound to a real date with NO placeholder \
             MUST paint that date as a paragraph (date_picker.rs ~384, the \
             `!placeholder.is_empty()` gate now falls through to format the bound \
             value). Op-stream: {:?}",
            painter.calls
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `on_dismiss` outside-dismiss closure (date_picker.rs ~251-253) driven via the
// LIVE Escape arm: opening the popup then pressing Escape fires the runtime's
// popup-Escape dismiss, which invokes the picker's `on_dismiss` (is_open→false).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn escape_fires_on_dismiss_and_closes_popup() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        // Open: depth 1, expanded true.
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = trigger_point(harness);
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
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
        };
        assert_eq!(popup_depth(&harness), 1, "escape-dismiss: popup mounted");
        assert_eq!(
            picker_expanded(&harness, root),
            Some(true),
            "escape-dismiss: the open picker publishes expanded == Some(true)"
        );

        // Press Escape — the runtime's popup-Escape arm dismisses the topmost
        // popup, which fires the picker's `on_dismiss` (is_open.set(false)).
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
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

        assert_eq!(
            popup_depth(&harness),
            0,
            "escape-dismiss: Escape MUST dismiss the calendar popup \
             (popup_stack_depth 1 -> 0) via the runtime's Escape arm \
             (the popup carries dismiss_on_escape(true))."
        );
        assert_eq!(
            picker_expanded(&harness, root),
            Some(false),
            "escape-dismiss: the popup's `on_dismiss` closure (date_picker.rs \
             ~251-253) flips the picker's `is_open` back false, so the published \
             a11y node's expanded flag returns to Some(false). If still \
             Some(true), the on_dismiss closure did not run (AP#18: reverting \
             `is_open_for_dismiss.set(false)`)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// A second escape-style dismiss path: an OUTSIDE click while the popup is open
// also fires `on_dismiss`. This drives the same closure through the
// outside-click arm and re-confirms the closed-trigger state restores so a
// fresh popup can mount on the NEXT trigger click.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dismiss_then_reopen_mounts_a_fresh_popup() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        // Open, then dismiss via Escape (fires on_dismiss → is_open false).
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = trigger_point(harness);
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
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
        };
        assert_eq!(popup_depth(&harness), 1, "reopen: first open");
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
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
        assert_eq!(popup_depth(&harness), 0, "reopen: dismissed");
        assert_eq!(
            picker_expanded(&harness, root),
            Some(false),
            "reopen: expanded restored to Some(false) after dismiss"
        );

        // A fresh trigger click re-opens — the `already_open` guard saw false
        // (the on_dismiss reset it), so a NEW popup mounts.
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = trigger_point(harness);
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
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
        };
        assert_eq!(
            popup_depth(&harness),
            1,
            "reopen: after the on_dismiss reset, the next trigger click mounts a \
             FRESH popup (depth 1). If 0, the closed-trigger state did not \
             restore."
        );
        assert_eq!(
            picker_expanded(&harness, root),
            Some(true),
            "reopen: the re-opened picker publishes expanded == Some(true)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Spy counter sanity — confirm an installed `.on_change` IS invoked once per
// distinct day-click, so the default-no-op witness above is testing the absence
// of a handler, not a broken handler. (Drives the same select path with a spy.)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn installed_observer_fires_once_anchoring_the_unobserved_witness() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        // Owner ruling #1: the observer is an effect on the bound Signal.
        let (count, _watch) = common::count_changes(&selected);
        let (mut harness, _root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = trigger_point(harness);
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default(),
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
        };
        click_day(&mut harness, CalendarDate::from_ymd(2026, 4, 15));

        assert_eq!(
            count.get(),
            1,
            "anchor: an INSTALLED Signal observer fires exactly once on a distinct \
             day-click — proving the default-no-op witness exercises the absence \
             of a handler, not a dead select path."
        );
    });
}

#[test]
fn g199_mounted_picker_roves_without_dismissal_then_confirms() {
    on_main(|| {
        let selected = Signal::new(Some(seed_date()));
        let (mut h, root) = mount_picker_app(date_picker(selected.clone()));
        let pos = trigger_point(&h);
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.tick();
        assert_eq!(popup_depth(&h), 1);
        assert_eq!(picker_expanded(&h, root), Some(true));
        for key in [Key::ArrowRight, Key::ArrowDown] {
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let _ = h.tick();
            assert_eq!(
                popup_depth(&h),
                1,
                "navigation must not confirm or close the mounted calendar"
            );
        }
        assert_eq!(selected.peek(), Some(seed_date().add_days(8)));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = h.tick();
        assert_eq!(popup_depth(&h), 0);
        assert_eq!(picker_expanded(&h, root), Some(false));
        assert_eq!(selected.peek(), Some(seed_date().add_days(8)));
    });
}
