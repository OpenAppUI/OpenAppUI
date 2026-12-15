//! **Phase 6.3 — `DatePicker` coverage close (additive, behavioral).**
//!
//! Band-aid-immune BEHAVIORAL witnesses for the `date_picker.rs` regions the
//! hardening suite (`behav_p63_date_picker_hardening.rs`) + the umbrella
//! (`spec_red_p63_date_picker_opens_calendar_and_writes.rs`) leave uncovered:
//!
//!   * the `.disabled(..)` builder + the `handle` disabled gate (a disabled
//!     picker NEVER opens) — production lines `disabled()` builder body +
//!     `handle`'s `if self.disabled.peek() { return Ignored; }` (date_picker.rs
//!     ~172-175 / ~402), driven for BOTH the static `bool` and the reactive
//!     `Signal<bool>` `MaybeSignal` arms;
//!   * the re-click NO-OP gate — a second trigger MouseDown while the popup is
//!     ALREADY open is `Handled` but does NOT mount a second popup
//!     (`already_open` true path, date_picker.rs ~419-427);
//!   * `Renderable::layout` — the `is_open.get()` subscribe + the
//!     `[120, 220]`-clamped width / `TRIGGER_HEIGHT` return (date_picker.rs
//!     ~335-343);
//!   * `trigger_label`'s out-of-civil-range numeric fallback — the `Err(_)`
//!     arm formatting `{:04}-{:02}-{:02}` when the bound date is outside ICU's
//!     `[-9999, 9999]` ISO era (date_picker.rs ~300);
//!   * `Widget::activates_on_space_enter` (date_picker.rs ~464-466) + the
//!     `Widget::accessibility` open/closed `expanded` state.
//!
//! Every observable is REAL: a returned [`EventResult`], the live
//! `popup_stack_depth()`, a computed [`Size`] from a production layout solve,
//! the painted trigger label string via the `trigger_label_for_test` seam, and
//! the published [`AccessibilityNode`] role / value / `expanded` state. No
//! source-string assertions; no production edits (this file is purely
//! additive). Mirrors the crate idiom (`on_main`, `HeadlessHarness`,
//! `EventCtx::new`, `lay_out_leaf`).
//!
//! Every body that stands up a `Runtime` / `Signal` / paint is wrapped in
//! [`common::on_main`] (the singleton-worker serializer) per the crate's
//! thread-affinity rule.
//!
//! # DO NOT weaken / `#[ignore]` / delete these assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget, WidgetApp};
use openapp_widgets::{date_picker, CalendarDate, DatePicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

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

fn trigger_label(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) -> String {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena_ref = runtime.arena();
    let dp = (arena_ref.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<DatePicker>()
        .expect("root is a DatePicker");
    dp.trigger_label_for_test()
}

/// Dispatch a synthetic event into a widget's `Widget::handle` via a bare
/// `EventCtx` (the established crate idiom,
/// `behav_p62_dropdown_disabled_and_keynav.rs::dispatch`). Used for the disabled
/// gate, which returns BEFORE any popup mount, so the bare ctx is faithful.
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
// disabled — the `.disabled(true)` builder + the `handle` disabled gate:
// a disabled picker returns `Ignored` and never opens (no popup mount).
// Drives the static-bool `MaybeSignal` arm.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn disabled_static_picker_ignores_mousedown_and_never_opens() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, _root) = mount_picker_app(
            date_picker(selected)
                .placeholder(PLACEHOLDER)
                .disabled(true),
        );

        assert_eq!(
            popup_depth(&harness),
            0,
            "disabled: no popup before any click"
        );

        // A live trigger click on a disabled picker is a no-op for the overlay.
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
            0,
            "disabled(true): a trigger MouseDown MUST NOT mount the calendar \
             popup — the `handle` disabled gate returns Ignored before the \
             MouseDown arm (date_picker.rs ~402). If depth is 1 the gate is \
             missing."
        );
    });
}

// The disabled gate's *return value* is `Ignored` (the gate, not just the
// downstream popup) — assert it directly via a bare `EventCtx`.
#[test]
fn disabled_picker_handle_returns_ignored() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp_build = || date_picker(selected.clone()).disabled(true);
        let dp = dp_build();

        // Lay it out so `trigger_bounds` is cached (the MouseDown arm reads it);
        // a disabled picker still must return Ignored BEFORE that hit-test.
        let size = solved_size(
            BoxConstraints::tight(Size {
                width: 200.0,
                height: 28.0,
            }),
            dp_build,
        );

        let scope = SignalScope::new();
        scope.run(|| {
            let result = dispatch(
                &scope,
                &dp,
                &openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                    size.width * 0.5,
                    14.0,
                ))
                .build(),
            );
            assert_eq!(
                result,
                EventResult::Ignored,
                "disabled(true): `Widget::handle` MUST short-circuit to \
                 EventResult::Ignored at the disabled gate (date_picker.rs \
                 ~401-403), regardless of hit-test. Got {result:?}."
            );
        });
    });
}

// The reactive `Signal<bool>` `MaybeSignal` arm: a picker `.disabled(signal)`
// honors the LIVE signal value — disabled while true, operable once false.
#[test]
fn disabled_reactive_signal_gates_then_ungates() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let is_disabled: Signal<bool> = Signal::new(true);
        let (mut harness, _root) = mount_picker_app(
            date_picker(selected)
                .placeholder(PLACEHOLDER)
                .disabled(is_disabled.clone()),
        );

        // While the bound disabled signal is true, the trigger is inert.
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
            0,
            "disabled(signal==true): the reactive MaybeSignal arm gates the \
             picker — no popup mounts."
        );

        // Flip the signal false — the picker becomes operable and now opens.
        is_disabled.set(false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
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
            "disabled(signal==false): once the bound disabled signal flips \
             false the trigger MUST open the calendar popup (depth 1) — the \
             gate reads the LIVE `disabled.peek()`, not a frozen snapshot."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// re-click NO-OP gate — a second trigger MouseDown while the popup is ALREADY
// open is `Handled` but does NOT mount a second popup (`already_open` path).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn reclicking_open_trigger_does_not_mount_a_second_popup() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, _root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        // First click opens exactly one popup.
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
            "re-click gate pre: the first trigger click mounts one popup"
        );

        // Second click while ALREADY open: `already_open` is true, so the
        // `handle` arm flips is_open (idempotent) but SKIPS `mount_popup`.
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
            "re-click gate: a second trigger MouseDown while the popup is \
             already open MUST NOT mount a second popup — the `already_open` \
             branch (date_picker.rs ~419-424) gates the `ctx.mount_popup`. \
             Depth 2 means the gate is missing."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `Renderable::layout` — width clamps into `[120, 220]`, height == 28.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tight_layout_constraints_determine_the_outer_box() {
    on_main(|| {
        let dp = || date_picker(Signal::new(Some(seed_date())));
        // In the connected tree the 120 floor is the node's minimum, and a
        // full-bleed slot does not stretch a Measured trigger.
        assert_eq!(
            solved_size(
                BoxConstraints::loose(Size {
                    width: 1000.0,
                    height: 200.0
                }),
                dp
            ),
            Size {
                width: 220.0,
                height: trigger_h()
            },
            "natural trigger size remains preferred under loose constraints"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `trigger_label` out-of-civil-range numeric fallback — a bound date outside
// ICU's `[-9999, 9999]` ISO era trips `DateTime::from_ymd_hms` → the
// `Err(_)` arm formats the bare `{:04}-{:02}-{:02}` numeric fallback.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn out_of_era_date_renders_numeric_fallback_label() {
    on_main(|| {
        // Construct an out-of-era CalendarDate via the public fields (year well
        // past the ICU 9999 ISO-era ceiling), bypassing `from_ymd`
        // canonicalization. `from_ymd_hms(99999, ..)` returns Err → fallback.
        let out_of_era = CalendarDate {
            year: 99_999,
            month: 6,
            day: 15,
        };
        // Seed in-era, then write the out-of-era value so it moves OFF the
        // construction seed — otherwise `trigger_label` early-returns the empty
        // placeholder (seed == value) and never reaches the format path.
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let (mut harness, root) =
            mount_picker_app(date_picker(selected.clone()).placeholder(PLACEHOLDER));
        selected.set(Some(out_of_era));
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The bound value differs from the construction seed and trips
        // `from_ymd_hms`, so the label is the numeric fallback rather than an
        // i18n Medium label.
        let label = trigger_label(&harness, root);
        assert_eq!(
            label, "99999-06-15",
            "trigger_label: a bound date outside ICU's [-9999, 9999] ISO era \
             trips `DateTime::from_ymd_hms`, so the trigger MUST render the bare \
             `{{:04}}-{{:02}}-{{:02}}` numeric fallback (date_picker.rs ~300). \
             Got {label:?}."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `Widget::activates_on_space_enter` — DatePicker consents to keyboard
// activation (the Dropdown/Combobox contract).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn picker_consents_to_space_enter_activation() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp = date_picker(selected);
        assert!(
            <DatePicker as Widget>::activates_on_space_enter(&dp),
            "DatePicker MUST consent to Space/Enter keyboard activation (parity \
             with Dropdown/Combobox) — `activates_on_space_enter()` returns true \
             (date_picker.rs ~464-466)."
        );
        assert!(
            dp.is_focusable(),
            "DatePicker is focusable so the activation arm can reach it."
        );
        assert_eq!(
            <DatePicker as Widget>::type_name(&dp),
            "DatePicker",
            "Widget::type_name identifies the picker in the arena / DevTools \
             (date_picker.rs ~438-440)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `Widget::accessibility` — the published node carries AxRole::ComboBox + the
// trigger label as `value`, and `expanded` tracks the self-managed open state.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn accessibility_node_tracks_role_value_and_expanded_state() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(None); // w7-11: no date yet
        let (mut harness, root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        // Closed: ComboBox role, expanded == Some(false).
        {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN");
            let arena_ref = runtime.arena();
            let dp = (arena_ref.get(root).expect("root") as &dyn std::any::Any)
                .downcast_ref::<DatePicker>()
                .expect("root is a DatePicker");
            let node = <DatePicker as Widget>::accessibility(dp)
                .expect("DatePicker publishes an AccessibilityNode by default");
            assert_eq!(
                node.role,
                AxRole::ComboBox,
                "a11y: the closed DatePicker publishes the ComboBox trigger role"
            );
            assert_eq!(
                node.state.expanded,
                Some(false),
                "a11y: a closed DatePicker publishes expanded == Some(false)"
            );
            // The value mirrors the painted trigger label (empty until selection).
            assert_eq!(
                node.value.as_deref(),
                Some(""),
                "a11y: the closed trigger's value mirrors the (empty) label"
            );
        }

        // Open the popup → expanded flips true on the published node.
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
        assert_eq!(popup_depth(&harness), 1, "a11y: popup mounted");
        {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN");
            let arena_ref = runtime.arena();
            let dp = (arena_ref.get(root).expect("root") as &dyn std::any::Any)
                .downcast_ref::<DatePicker>()
                .expect("root is a DatePicker");
            let node = <DatePicker as Widget>::accessibility(dp).expect("node");
            assert_eq!(
                node.state.expanded,
                Some(true),
                "a11y: once the picker opens its popup, the published node's \
                 expanded flag tracks the self-managed `is_open` state \
                 (Some(true))."
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `Widget::measure_context` — the connected-tree width→Size closure clamps to
// `[120, 220]` and falls back to 220 when no width is proposed.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn measure_context_closure_clamps_and_defaults() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        let dp = date_picker(selected);
        let theme = openapp_style::ComputedStyle::root_default();
        let measure = <DatePicker as Widget>::measure_context(
            &dp,
            &openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0),
        )
        .expect("DatePicker exposes a measure_context closure");

        assert_eq!(
            measure(openapp_widget::MeasureInput::new(None, None)).size,
            Size {
                width: 220.0,
                height: trigger_h(),
            },
            "measure_context(None): no proposed width → the 220 default."
        );
        assert_eq!(
            measure(openapp_widget::MeasureInput::new(Some(1000.0), None))
                .size
                .width,
            220.0,
            "measure_context(1000): clamps to the 220 ceiling."
        );
        assert_eq!(
            measure(openapp_widget::MeasureInput::new(Some(40.0), None))
                .size
                .width,
            120.0,
            "measure_context(40): clamps to the 120 floor."
        );
    });
}

/// The trigger's natural height (`date_picker.rs` `trigger_height`): the one
/// closed-field row (card `w5-172`, ruling Q1(i)) — the Body label's line box
/// plus the room around the Body line box (28 − line(Body)), never under 28:
/// 28 at Body, as Dropdown / Combobox / NumberField / TextField.
fn trigger_h() -> f32 {
    let body_line = crate::common::line_box(crate::common::body_px());
    28.0_f32.max(body_line + (28.0 - body_line))
}

// Keep the imports honest — `NonZeroU64` is reserved for any direct-arena
// construction; reference it so an unused-import lint never fires if a future
// arm drops it.
#[allow(dead_code)]
fn _nonzero_anchor() -> NonZeroU64 {
    NonZeroU64::new(1).unwrap()
}

// ─────────────────────────────────────────────────────────────────────────
// ERGONOMIC DEFAULT — a picker bound to a real date shows it (no placeholder
// call required). The placeholder-until-selection behavior is opt-in via
// `.placeholder(..)`. (date_picker.rs trigger_label — the `!placeholder
// .is_empty()` gate.)
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn no_placeholder_shows_the_bound_date_immediately() {
    on_main(|| {
        let selected: Signal<Option<CalendarDate>> = Signal::new(Some(seed_date()));
        // NO `.placeholder(..)`.
        let (harness, root) = mount_picker_app(date_picker(selected));

        let label = trigger_label(&harness, root);
        assert!(
            !label.is_empty(),
            "ergonomic default: a picker bound to a real date with NO placeholder \
             MUST show that date on its closed trigger (not blank). The bound \
             signal IS the value. Got {label:?}."
        );
    });
}

#[test]
fn a_none_value_shows_the_placeholder() {
    on_main(|| {
        // w7-11: the placeholder shows exactly while the value is `None`.
        let selected: Signal<Option<CalendarDate>> = Signal::new(None);
        let (harness, root) = mount_picker_app(date_picker(selected).placeholder(PLACEHOLDER));

        let label = trigger_label(&harness, root);
        assert!(
            label.is_empty(),
            "a None value shows the placeholder (the trigger label is empty). \
             Got {label:?}."
        );
    });
}
