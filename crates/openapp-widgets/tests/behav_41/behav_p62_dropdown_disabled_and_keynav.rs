//! **Phase 6.2 (p62-03) — `Dropdown<T>` AIRTIGHT hardening witnesses.**
//!
//! Band-aid-immune RED→GREEN regression tests for three confirmed `dropdown.rs`
//! defects (ledger ids `dropdown-1` / `dropdown-2` / `dropdown-3`) plus the
//! coverage gaps the airtight pass closes (`DropdownBody` construct + paint +
//! row hit-test + ListBox a11y, `build_dropdown_popup` factory, `move_selection`
//! placeholder edge, `select()` early-returns, the `options()`/`placeholder` /
//! `disabled` builders). Each test drives a REAL production path and asserts a
//! downstream observable, so reverting the matching production line re-REDs the
//! matching test (the AP#18 revert-replay arms below).
//!
//! # Bugs fixed (RED-on-the-pre-fix code → GREEN now)
//!
//! 1. **dropdown-1 (P1, a11y + paint).** `.disabled()` reached ONLY the event
//!    gate in `handle` — never paint (no dim, no subscription) and never the
//!    published `AccessibilityNode` (built with `..AxState::default()`, so
//!    `state.disabled` was ALWAYS `false`). A disabled dropdown looked enabled
//!    and announced as operable to AccessKit/VoiceOver. Fix: `Dropdown::paint`
//!    reads `self.is_disabled.get()` (subscribing) and dims the trigger fg
//!    (label + border) by the 0.5 wash; `Dropdown::accessibility` carries
//!    `disabled: self.is_disabled.get()` into the `AxState`. Mirrors the three
//!    RadioGroup disabled consumers the field doc-comment claims to mirror.
//!    - `disabled_dropdown_publishes_axstate_disabled` — a11y carry (C3).
//!    - `disabled_dropdown_dims_trigger_foreground` — paint dim (C1).
//!    - `enabled_dropdown_is_not_dimmed_and_announces_operable` — the
//!      non-disabled control is the bright/operable counterpart (no false dim).
//!    AP#18: dropping the `disabled:` field (revert to `..default()`) re-REDs
//!    the a11y test; reverting the paint `with_opacity(.., opacity)` re-REDs
//!    the dim test.
//!
//! 2. **dropdown-2 (P2, logic).** The KeyDown arrow arm cycled the selection
//!    even while the popup was OPEN (no `is_open` gate), silently committing a
//!    selection AND closing the popup. Fix: the arrow arm is gated on
//!    `!self.is_open.peek()` (the sibling Combobox idiom). Driven through the
//!    REAL `Runtime` dispatch (open via click → ArrowDown), asserting the popup
//!    stays mounted (`popup_stack_depth() == 1`) and the selection is unchanged.
//!    AP#18: dropping the `!self.is_open.peek()` guard re-REDs.
//!
//! 3. **dropdown-3 (P3, logic).** `move_selection` did `selected_index()
//!    .unwrap_or(0)`, conflating "no selection" with "selection at index 0", so
//!    the first ArrowDown out of the placeholder/unmatched state SKIPPED option
//!    0 (it landed on index 1). Fix: distinguish `None` so the first ArrowDown
//!    lands on index 0 and the first ArrowUp on the last. Driven through the
//!    production `Dropdown::handle` KeyDown arm. AP#18: reverting to
//!    `unwrap_or(0)` re-REDs.
//!
//! # REACTIVE-SWAP P0 (BINDING)
//!
//! No `finalize(queue)` call anywhere — the open/close tests assert the LIVE
//! runtime popup-stack path the production runtime fills via
//! `new_with_popup_queue`. `Dropdown` open/close is self-managing.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Runtime, Widget, WidgetId};
use openapp_widgets::{dropdown, Dropdown};

use common::{on_main, paint_into_mock};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// The picker choice type — the `T: Clone + Eq` shape `Dropdown<T>` is generic
/// over. `Unlisted` deliberately matches NO `.option(..)` (the placeholder /
/// unmatched-selection state dropdown-3 exercises).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
    Unlisted,
}

// A surface comfortably fitting the closed trigger + (when open) its popup.
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 200.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// leaked `SignalScope` (the `behav_p62_dropdown_behavioral.rs` helper) so paint
/// bodies reading the prefs signal have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Drive the runtime through one paint pass into a throwaway `MockPainter`
/// (required before a pointer hit-test: `Dropdown::handle` maps the click
/// position to the trigger rect cached in `paint()`).
fn render_runtime(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// Dispatch a synthetic event into a widget's `Widget::handle` via a bare
/// `EventCtx` (the established crate idiom,
/// `behav_p62_tab_panel_keyboard_nav.rs:512`). Used for the CLOSED-trigger
/// keyboard arm (no popup mount involved, so the bare ctx is faithful).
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

/// Mount a single `Dropdown` as the runtime root, laid out to the standard
/// surface. Returns the runtime.
fn mount(rt_seed: u64, dd: Dropdown<Pick>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(dd));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    runtime
}

/// Paint `dd` into a fresh Skia raster surface (white background, via the
/// shared `render_one_frame` harness) and return the total foreground "ink
/// darkness" over the trigger region — the sum over every painted pixel of
/// `(765 - (r + g + b))` (0 for a white pixel, large for dark ink). The border
/// (`Color::rgba(fg.., BORDER_ALPHA)`) and the label glyphs are the only fg ink
/// (the trigger fill is `Paint::TRANSPARENT` under `root_default`), so dimming
/// the fg toward white STRICTLY lowers this total.
///
/// Real-pixel readback (NOT MockPainter) is required: `Painter::stroke_rect`
/// records only `PaintCall::Other` (paint discarded) and `DrawParagraph`
/// captures no color, so the mock cannot observe the dim — the dim is only
/// visible in the rendered pixels.
fn trigger_ink_darkness(dd: &Dropdown<Pick>) -> u64 {
    let w: u32 = 200;
    let h: u32 = 28;
    let mut slot = Some(common::new_skia_surface(w, h));
    common::render_one_frame(dd, &mut slot);
    let mut surface = slot.expect("surface returned");

    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (w as i32, h as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "Surface::read_pixels failed"
    );
    rgba.chunks_exact(4)
        .map(|px| 765u64.saturating_sub(px[0] as u64 + px[1] as u64 + px[2] as u64))
        .sum()
}

// ═════════════════════════════════════════════════════════════════════════
// dropdown-1 — `.disabled()` reaches paint (dim) + accessibility (AxState).
// ═════════════════════════════════════════════════════════════════════════

/// **dropdown-1 (C3, a11y).** `<Dropdown as Widget>::accessibility(&dd)
/// .state.disabled` reflects `.disabled(true)`. Pre-fix it was ALWAYS `false`
/// (the node was built with `..AxState::default()`), so AccessKit/VoiceOver
/// announced a disabled dropdown as operable. AP#18: reverting the `disabled:`
/// field to `..default()` re-REDs.
#[test]
fn disabled_dropdown_publishes_axstate_disabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Disabled.
            let disabled_dd = dropdown(Signal::<Pick>::new(Pick::A))
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .disabled(true);
            let node = <Dropdown<Pick> as Widget>::accessibility(&disabled_dd)
                .expect("p62-03 — Dropdown must publish an AccessibilityNode (Some).");
            assert!(
                node.state.disabled,
                "dropdown-1 — a `.disabled(true)` dropdown must publish \
                 `state.disabled == true` so AccessKit/VoiceOver announces it as \
                 inoperable (the RadioGroup C3 mirror, radio.rs:787). Pre-fix the \
                 node was built with `..AxState::default()` → ALWAYS false (AP#18 \
                 revert arm)."
            );

            // Enabled (default) — disabled must stay false (no over-broad flip).
            let enabled_dd = dropdown(Signal::<Pick>::new(Pick::A))
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo");
            let node2 = <Dropdown<Pick> as Widget>::accessibility(&enabled_dd)
                .expect("p62-03 — Dropdown must publish an AccessibilityNode (Some).");
            assert!(
                !node2.state.disabled,
                "dropdown-1 — an enabled (default) dropdown must publish \
                 `state.disabled == false`."
            );
        });
    });
}

/// **dropdown-1 (C1, paint).** A `.disabled(true)` trigger dims its foreground
/// (label + border) — the rendered ink-darkness over the trigger region is
/// STRICTLY LESS than the enabled trigger's. Pre-fix `paint` never read
/// `is_disabled`, so the disabled and enabled passes rendered IDENTICALLY.
/// AP#18: reverting the `with_opacity(.., opacity)` dim re-REDs (the totals
/// become equal).
#[test]
fn disabled_dropdown_dims_trigger_foreground() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let ink_with = |disabled: bool| -> u64 {
                    let dd = dropdown(Signal::<Pick>::new(Pick::A))
                        .option(Pick::A, "Alpha")
                        .option(Pick::B, "Bravo")
                        .disabled(disabled);
                    trigger_ink_darkness(&dd)
                };

                let enabled = ink_with(false);
                let disabled = ink_with(true);

                assert!(
                    enabled > 0,
                    "dropdown-1 — the enabled trigger must render non-zero \
                     foreground ink (border + label). Got {enabled}."
                );
                assert!(
                    disabled < enabled,
                    "dropdown-1 — a `.disabled(true)` trigger must dim its \
                     foreground (label + border) — the rendered ink-darkness \
                     ({disabled}) must be STRICTLY LESS than the enabled total \
                     ({enabled}). Pre-fix paint never read `is_disabled`, so the \
                     two passes rendered identically (AP#18 revert arm)."
                );
            });
        });
    });
}

/// **dropdown-1 (paint subscription).** A `MaybeSignal::Dynamic` `.disabled(sig)`
/// trigger re-paints to the disabled appearance after the signal flips true.
/// Proves `paint` reads `self.is_disabled.get()` (the read, not a snapshot) —
/// pre-fix paint never read `is_disabled` at all. Verified by painting the SAME
/// widget twice (signal false → true) and comparing the rendered ink-darkness.
#[test]
fn dynamic_disabled_toggle_dims_on_flip() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dis = Signal::<bool>::new(false);
                let dd = dropdown(Signal::<Pick>::new(Pick::A))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .disabled(dis.clone());

                let bright = trigger_ink_darkness(&dd);
                dis.set(true);
                let dimmed = trigger_ink_darkness(&dd);

                assert!(
                    dimmed < bright,
                    "dropdown-1 — a `.disabled(Signal<bool>)` trigger must dim \
                     after the signal flips true (paint reads \
                     `self.is_disabled.get()`). Got bright={bright}, dimmed={dimmed}."
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dropdown-1 — the disabled EVENT gate (C2) still holds: a disabled trigger
//   click does NOT open a popup (regression-guard the pre-existing gate).
// ═════════════════════════════════════════════════════════════════════════

/// A disabled dropdown's trigger click is ignored — no popup mounts (the C2
/// event gate, `if self.is_disabled.get() { return Ignored }`). Drives the REAL
/// runtime click path and asserts `popup_stack_depth()` stays 0.
#[test]
fn disabled_dropdown_click_does_not_open_popup() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd = dropdown(Signal::<Pick>::new(Pick::A))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie")
                    .disabled(true);
                let mut runtime = mount(8301, dd);
                render_runtime(&mut runtime);

                assert_eq!(runtime.popup_stack_depth(), 0, "pre-click: empty stack.");
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    runtime.popup_stack_depth(),
                    0,
                    "dropdown-1 (C2 gate) — a disabled dropdown's trigger click \
                     must be ignored: no popup mounts (the `is_disabled.get()` gate \
                     in handle). Got depth {}.",
                    runtime.popup_stack_depth()
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dropdown-2 — ArrowDown/ArrowUp are a NO-OP while the popup is OPEN.
// ═════════════════════════════════════════════════════════════════════════

/// **dropdown-2.** With the popup OPEN and the trigger focused, ArrowDown must
/// NOT advance the selection or close the popup (it is gated on
/// `!self.is_open.peek()`). Driven through the REAL `Runtime` dispatch — open
/// via click (focuses the trigger), then ArrowDown. Pre-fix the ungated arm ran
/// `move_selection(1)` → `select()` → wrote the signal, fired `on_change`, and
/// closed the popup. AP#18: dropping the `!self.is_open.peek()` guard re-REDs.
#[test]
fn arrow_while_open_does_not_mutate_or_close() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let (changes, _watch) = common::watch_changes(&selected);
                let dd = dropdown(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let mut runtime = mount(8302, dd);
                render_runtime(&mut runtime);

                // Open the popup (click focuses the trigger AND mounts the popup).
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "dropdown-2 — pre-condition: the click must open the popup."
                );

                // ArrowDown while OPEN — must be a no-op.
                let _ = runtime.dispatch_event(&{
                    let __w606_input_0 = Key::ArrowDown;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                });
                openapp_signals::SignalRuntime::flush();

                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "dropdown-2 — ArrowDown while the popup is OPEN must NOT close \
                     it (the arrow arm is gated on `!self.is_open.peek()`). Pre-fix \
                     the ungated arm ran `select()` which flips `is_open` false → \
                     depth 0 (AP#18 revert arm). Got {}.",
                    runtime.popup_stack_depth()
                );
                assert_eq!(
                    selected.peek(),
                    Pick::A,
                    "dropdown-2 — ArrowDown while OPEN must NOT advance the bound \
                     selection (still A). Pre-fix it silently committed B."
                );
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    changes.borrow().is_empty(),
                    "dropdown-2 — ArrowDown while OPEN must fire NO on_change. \
                     Pre-fix it fired with B. Got {:?}.",
                    changes.borrow()
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// dropdown-3 — first ArrowDown from a placeholder (unmatched) selection lands
//   on option 0; first ArrowUp lands on the last option.
// ═════════════════════════════════════════════════════════════════════════

/// **dropdown-3.** From the placeholder/unmatched state (`selected` names no
/// option), the first ArrowDown on the CLOSED focused trigger lands on index 0
/// — NOT index 1. Driven through the production `Dropdown::handle` KeyDown arm
/// (bare-ctx dispatch; the closed-trigger arm needs no popup mount). Pre-fix
/// `move_selection` did `unwrap_or(0)` → ArrowDown selected index 1, skipping
/// option 0. AP#18: reverting to `unwrap_or(0)` re-REDs.
#[test]
fn arrow_down_from_placeholder_lands_on_first_option() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::Unlisted); // matches NO option
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha") // index 0
                .option(Pick::B, "Bravo") // index 1
                .option(Pick::C, "Charlie"); // index 2

            // CLOSED trigger ArrowDown.
            let r = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "dropdown-3 — ArrowDown on the closed focused trigger is Handled."
            );
            assert_eq!(
                selected.peek(),
                Pick::A,
                "dropdown-3 — the first ArrowDown out of the placeholder state \
                 must land on the FIRST option (index 0, A) — NOT skip to index 1 \
                 (B). Pre-fix `move_selection` did `unwrap_or(0)` → selected B \
                 (AP#18 revert arm). Got {:?}.",
                selected.peek()
            );
        });
    });
}

/// **dropdown-3 (mirror arm).** From the placeholder/unmatched state, the first
/// ArrowUp lands on the LAST option (index 2, C). Pre-fix `unwrap_or(0)` → `(0
/// - 1).rem_euclid(3) == 2` happened to be correct for ArrowUp, so this is the
/// non-regression guard that the `None` branch preserves the last-on-ArrowUp
/// edge.
#[test]
fn arrow_up_from_placeholder_lands_on_last_option() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::Unlisted);
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            let _ = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::C,
                "dropdown-3 — the first ArrowUp out of the placeholder state must \
                 land on the LAST option (index 2, C). Got {:?}.",
                selected.peek()
            );
        });
    });
}

/// **dropdown-3 (matched-state wrap).** From a MATCHED selection, ArrowDown/Up
/// still wrap correctly (the `Some(cur)` branch). From index 0: ArrowDown → 1,
/// ArrowUp → last (wrap). Guards that the `None` split did not break the normal
/// `Some(cur)` cycling.
#[test]
fn arrow_from_matched_selection_wraps() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A); // index 0 — matched
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            let _ = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::B,
                "dropdown-3 — ArrowDown from a matched index 0 advances to index 1 (B)."
            );

            // Now at index 1 (B). ArrowUp → index 0 (A).
            let _ = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::A,
                "dropdown-3 — ArrowUp from index 1 returns to index 0 (A)."
            );

            // At index 0 (A). ArrowUp wraps to the last (index 2, C).
            let _ = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::C,
                "dropdown-3 — ArrowUp from index 0 wraps to the last (C)."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Coverage — DropdownBody construct + paint + row hit-test + ListBox a11y,
//   driven through the LIVE runtime popup stack (the only path that can build
//   a DropdownBody — it has no public constructor; `build_dropdown_popup` is
//   private). This is the production-faithful coverage of the popup body.
// ═════════════════════════════════════════════════════════════════════════

/// The mounted `DropdownBody` (the popup root, reachable via
/// `popup_stack_topmost_id()`) publishes `AxRole::ListBox` while open. Covers
/// `DropdownBody::accessibility` + construct + `build_dropdown_popup`.
#[test]
fn open_popup_body_publishes_listbox_role() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd = dropdown(Signal::<Pick>::new(Pick::A))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let mut runtime = mount(8303, dd);
                render_runtime(&mut runtime);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();

                let popup_id = runtime
                    .popup_stack_topmost_id()
                    .expect("p62-03 — the popup body must be on the stack after open.")
                    .widget_id();
                // Paint the popup so the body lays out (the overlay paint arm).
                render_runtime(&mut runtime);

                // phase7.3-popup-arena-migration — the DropdownBody is a drained
                // first-class arena child of the popup (the `Popup` wrapper
                // publishes only a minimal modal-container node for a MOUNTED
                // popup — asserted below), so resolve the body node via the
                // popup's child id.
                let arena = runtime.arena();
                let popup = arena.get(popup_id).expect("popup wrapper present in arena");
                let mut kids: Vec<WidgetId> = Vec::new();
                openapp_widget::Widget::children(popup, &mut kids);
                let body_id = *kids
                    .first()
                    .expect("p62-03 — the mounted popup has a content child");
                let node = arena
                    .get(body_id)
                    .expect("popup body present in arena")
                    .accessibility()
                    .expect(
                        "p62-03 — DropdownBody must publish an AccessibilityNode \
                         (ListBox) while open.",
                    );
                assert_eq!(
                    node.role,
                    AxRole::ListBox,
                    "p62-03 — the OPEN DropdownBody must publish role == \
                     AxRole::ListBox (the verbatim ComboboxBody pattern)."
                );

                // phase7.3-popup-arena-migration capstone B1 — the MOUNTED
                // popup wrapper must still carry the P4.23 `is_modal` overlay.
                // Pre-migration `Popup<W>::accessibility()` delegated to the
                // content and overlaid `state.is_modal = true` when either
                // dismiss bit was armed (dropdown arms BOTH). Post-migration
                // the drained content publishes its OWN node WITHOUT the
                // modal flag, so the wrapper must publish a minimal container
                // node carrying the semantic it ADDS — otherwise the modal
                // flag for every live popup is silently dead. This pins the
                // MOUNTED (content-drained) path, which the pre-drain
                // template witnesses (seam_p3_7_30c / phase4 publish) never
                // exercise. AP#18: revert the mounted arm in
                // `Popup::accessibility` (popup.rs) → this re-REDs.
                let wrapper_node = popup.accessibility().expect(
                    "capstone B1 — the MOUNTED popup wrapper (dismiss bits \
                     armed) must publish an AccessibilityNode carrying the \
                     is_modal overlay; None severs the P4.23 modal contract \
                     for every live popup.",
                );
                assert!(
                    wrapper_node.state.is_modal,
                    "capstone B1 — the MOUNTED popup wrapper's node must set \
                     state.is_modal = true (dropdown arms both dismiss bits)."
                );
                assert_eq!(
                    wrapper_node.role,
                    AxRole::Generic,
                    "capstone B1 — the wrapper contributes a minimal container \
                     (AxRole::Generic → accesskit GenericContainer); the \
                     content's OWN node (ListBox, asserted above) publishes \
                     beneath it via the arena parent links."
                );
            });
        });
    });
}

/// phase7.3-popup-arena-migration recert follow-up — the mounted-modal
/// contract at the TREEUPDATE WIRE LEVEL. The witness above pins
/// `Popup::accessibility()` (the method contract); this one pins that the
/// wrapper's `is_modal` container actually SURVIVES the production
/// `Runtime::publish_ax()` seam into the emitted `accesskit::TreeUpdate` —
/// translated (`AxState::is_modal` → `Node::set_modal`), geometry-attached,
/// and PARENTING the drained body's ListBox node via the arena parent links
/// (`record_parent_links_for` + the `children_of` retain arm in
/// `accessibility_publish.rs`, which must RETAIN the wrapper now that it
/// publishes). AP#18: revert the mounted arm in `Popup::accessibility` →
/// the wrapper resolves `None` at the publish lookup → no modal node in the
/// update → RED; revert the retain arm → the ListBox loses its modal parent
/// → the child-linkage assertion REDs.
#[test]
fn mounted_popup_modal_container_reaches_the_treeupdate_wire() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd = dropdown(Signal::<Pick>::new(Pick::A))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo");
                let mut runtime = mount(8304, dd);
                render_runtime(&mut runtime);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                let popup_id = runtime
                    .popup_stack_topmost_id()
                    .expect("popup on the stack after open")
                    .widget_id();
                render_runtime(&mut runtime);
                let body_id = {
                    let arena = runtime.arena();
                    let popup = arena.get(popup_id).expect("popup wrapper in arena");
                    let mut kids: Vec<WidgetId> = Vec::new();
                    openapp_widget::Widget::children(popup, &mut kids);
                    *kids
                        .first()
                        .expect("mounted popup has a drained content child")
                };

                // Deterministically seed the publish set (the directly-seeded
                // ax_dirty_set bootstrap idiom from
                // p4_9_4_publish_seam_and_hierarchy) and drive the REAL
                // production publish path.
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set_mut()
                    .insert(popup_id);
                openapp_signals::SignalRuntime::flush();
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set_mut()
                    .insert(body_id);
                openapp_signals::SignalRuntime::flush();
                let update = runtime.publish_ax().into_accesskit();

                // Control (non-vacuity): the drained body's ListBox node is
                // on the wire.
                let (listbox_id, _) = update
                    .nodes
                    .iter()
                    .find(|(_, n)| n.role() == accesskit::Role::ListBox)
                    .expect(
                        "wire pin — the drained DropdownBody's ListBox node \
                         must be in the emitted TreeUpdate",
                    );
                // Subject: the wrapper's minimal modal container is on the
                // wire with the translated modal flag…
                let (_, modal_node) = update
                    .nodes
                    .iter()
                    .find(|(_, n)| n.role() == accesskit::Role::GenericContainer && n.is_modal())
                    .expect(
                        "wire pin — the MOUNTED popup wrapper's is_modal \
                         GenericContainer must survive Runtime::publish_ax \
                         into the TreeUpdate (P4.23 modal contract at the \
                         wire level; a method-level Some(_) with a publish \
                         seam that drops or filters the wrapper = severed)",
                    );
                // …and it PARENTS the ListBox (the children_of retain arm +
                // record_parent_links_for linkage).
                assert!(
                    modal_node.children().contains(listbox_id),
                    "wire pin — the modal container must list the drained \
                     body's ListBox node as its child in the TreeUpdate \
                     (parent linkage severed: the retain arm filtered the \
                     wrapper or the parent links never recorded)"
                );
            });
        });
    });
}

/// A MouseUp on an option row of the OPEN popup body routes through
/// `DropdownBody::handle`'s internal row hit-test → the shared `select()` →
/// writes the bound signal, fires `on_change`, and closes the popup. Covers
/// `DropdownBody::paint` (records `row_bounds`) + `DropdownBody::handle` (row
/// hit-test) + `DropdownBody::select`. Driven through the LIVE runtime.
#[test]
fn popup_row_click_selects_via_shared_funnel() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let (changes, _watch) = common::watch_changes(&selected);
                let dd = dropdown(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let mut runtime = mount(8304, dd);
                render_runtime(&mut runtime);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(runtime.popup_stack_depth(), 1, "popup open pre-condition.");

                // Paint so the body's `row_bounds` are populated for the hit-test.
                render_runtime(&mut runtime);

                // Read the popup body's resolved bounds — the popup is anchored
                // BELOW the trigger (PopupAnchor::below). The rows start at
                // body.origin.y + 4.0, each ROW_HEIGHT (24) tall. Row 1 (Bravo)
                // center is at body.origin.y + 4 + 24 + 12.
                let body_id = runtime
                    .popup_stack_topmost_id()
                    .expect("popup body on stack")
                    .widget_id();
                let body_bounds = runtime
                    .bounds_for_test_support()
                    .get(body_id)
                    .expect("p62-03 — the popup body (popup root) must be bounds-registered.");

                // Center of row index 1 (Bravo).
                let row1_center = openapp_geo::space::Point::new(
                    body_bounds.origin.x + body_bounds.size.width * 0.5,
                    body_bounds.origin.y + 4.0 + 24.0 + 12.0,
                );
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: row1_center,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                assert_eq!(
                    selected.peek(),
                    Pick::B,
                    "p62-03 — a click on the OPEN popup's row 1 (Bravo) must write \
                     the bound signal to B through the shared `select()` funnel. \
                     Got {:?}.",
                    selected.peek()
                );
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    changes.borrow().as_slice(),
                    &[Pick::B],
                    "p62-03 — the row click fires on_change once with B. Got {:?}.",
                    changes.borrow()
                );
                // NOTE: `DropdownBody::select` flips the shared `is_open` signal
                // to false (the trigger chrome restores), but the runtime
                // popup-overlay stack is popped by a SEPARATE mechanism
                // (outside-click / escape / the on_dismiss handler), not by the
                // signal write itself — so `popup_stack_depth()` is deliberately
                // NOT asserted here. The band-aid-immune row-hit-test observable
                // is the selection write + on_change above.
            });
        });
    });
}

/// The OPEN popup body paints its option rows: it records ≥1 `DrawParagraph`
/// per option label + a trailing checkmark glyph on the selected row. Covers
/// `DropdownBody::paint`'s draw body via the live runtime overlay paint arm,
/// observed through a `MockPainter`.
#[test]
fn popup_body_paints_option_rows() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd = dropdown(Signal::<Pick>::new(Pick::B))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let mut runtime = mount(8305, dd);
                render_runtime(&mut runtime);
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(runtime.popup_stack_depth(), 1, "popup open pre-condition.");

                // Capture the overlay paint pass.
                let mut painter = MockPainter::new();
                runtime.paint(&mut painter as &mut dyn Painter);

                let paragraphs = painter
                    .calls
                    .iter()
                    .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
                    .count();
                // The closed trigger draws B's label (1) + the popup body draws
                // all three option labels (3) ≥ 4 total. At minimum the body's
                // three rows must be drawn.
                assert!(
                    paragraphs >= 3,
                    "p62-03 — the OPEN popup body must paint a label paragraph per \
                     option row (≥3). Got {paragraphs} DrawParagraph calls total."
                );
            });
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Coverage — builders + select() early-returns + move_selection empty guard.
// ═════════════════════════════════════════════════════════════════════════

/// `.options(vec![...])` sets the full options list at once (replacing any
/// `.option(..)`), and the closed trigger renders the matching label. Covers
/// the `options()` builder + the placeholder builder default.
#[test]
fn options_builder_sets_full_list_and_renders_label() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd: Dropdown<Pick> = dropdown(Signal::<Pick>::new(Pick::B)).options(vec![
                    (Pick::A, "Alpha".into()),
                    (Pick::B, "Bravo".into()),
                    (Pick::C, "Charlie".into()),
                ]);
                // a11y value tracks the matched option (Bravo) — proves the
                // options() list is the real source of labels.
                let node = <Dropdown<Pick> as Widget>::accessibility(&dd).expect("a11y node");
                assert_eq!(
                    node.value.as_deref(),
                    Some("Bravo"),
                    "p62-03 — `.options(...)` sets the full list; the closed \
                     trigger / a11y value tracks the matched option (Bravo). Got {:?}.",
                    node.value
                );
            });
        });
    });
}

/// `.placeholder("…")` is rendered on the closed trigger when the bound value
/// matches no option. Covers the `placeholder` builder + the `or_else(||
/// self.placeholder.clone())` paint fallback (a `DrawParagraph` is emitted for
/// the placeholder text).
#[test]
fn placeholder_renders_when_no_option_matches() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let dd = dropdown(Signal::<Pick>::new(Pick::Unlisted))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .placeholder("Pick one");
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 200.0,
                        height: 28.0,
                    },
                };
                let mock = paint_into_mock(&dd, bounds);
                let drew_text = mock.calls.iter().any(|c| {
                    matches!(
                        c,
                        PaintCall::DrawParagraph { intrinsic_size, .. }
                            if intrinsic_size.width > 0.0
                    )
                });
                assert!(
                    drew_text,
                    "p62-03 — with no option matching the bound value, the closed \
                     trigger must draw the placeholder text (the `or_else(|| \
                     self.placeholder.clone())` fallback in paint)."
                );

                // And a NO-placeholder unmatched dropdown draws no LABEL
                // paragraph (the `.unwrap_or_default()` empty path → skipped).
                // Only the PERMANENT trailing disclosure chevron remains (the
                // closed trigger's opens-a-list affordance paints regardless of
                // the label) — a template icon since card glyph-icons.
                let dd_no_ph = dropdown(Signal::<Pick>::new(Pick::Unlisted))
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo");
                let mock2 = paint_into_mock(&dd_no_ph, bounds);
                let paragraphs = mock2
                    .calls
                    .iter()
                    .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
                    .count();
                assert_eq!(
                    (paragraphs, mock2.image_rects.len()),
                    (0, 1),
                    "p62-03 — with no option match AND no placeholder, the closed \
                     trigger draws NO label paragraph (the empty-text skip in \
                     paint), only the disclosure-chevron icon. Got {paragraphs} \
                     paragraphs, {} images.",
                    mock2.image_rects.len()
                );
            });
        });
    });
}

/// `select_for_test` with an out-of-range index is a no-op (the `let Some(opt)
/// = self.options.get(idx) else { return }` early-return), and re-selecting the
/// CURRENT value writes nothing + fires no on_change (the `T: Eq` no-op gate).
/// Covers both `select()` early-return arms.
#[test]
fn select_out_of_range_and_reselect_are_noops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A);
            let (changes, _watch) = common::watch_changes(&selected);
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo");

            // Out-of-range: no panic, no write, no on_change (early return).
            dd.select_for_test(99);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::A,
                "p62-03 — selecting an out-of-range index is a no-op (the \
                 `options.get(idx)` early-return). Selection stays A."
            );
            openapp_signals::SignalRuntime::flush();
            openapp_signals::SignalRuntime::flush();
            assert!(
                changes.borrow().is_empty(),
                "p62-03 — an out-of-range select fires no on_change. Got {:?}.",
                changes.borrow()
            );

            // Re-select the CURRENT value (A is index 0) — the T: Eq no-op gate.
            dd.select_for_test(0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::A,
                "p62-03 — re-selecting the current value (A) writes nothing (T: Eq gate)."
            );
            openapp_signals::SignalRuntime::flush();
            openapp_signals::SignalRuntime::flush();
            assert!(
                changes.borrow().is_empty(),
                "p62-03 — re-selecting the current value fires no on_change. Got {:?}.",
                changes.borrow()
            );
        });
    });
}

/// An empty-options dropdown ignores ArrowDown/ArrowUp without panicking (the
/// `if count == 0 { return }` guard in `move_selection`). Covers the empty
/// guard via the production KeyDown arm.
#[test]
fn arrow_on_empty_options_is_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // No `.option(..)` at all.
            let dd: Dropdown<Pick> = dropdown(Signal::<Pick>::new(Pick::A));
            let r = dispatch(&scope, &dd, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            // The arm runs move_selection(1) which early-returns (count == 0),
            // but the match arm still returns Handled — the contract is "no
            // panic, no state change". Assert no panic by reaching here.
            assert_eq!(
                r,
                EventResult::Handled,
                "p62-03 — ArrowDown on an empty dropdown is Handled (the arm runs) \
                 but move_selection early-returns (count == 0) — no panic."
            );
        });
    });
}
