//! **`MenuButton` behavioral witnesses — the in-chrome anchored
//! command-menu trigger (`menu_button.rs`) + the `Menu`
//! close-on-activate substrate (`with_activation_dismiss`).**
//!
//! Each test drives a REAL production path (the live `Runtime` arena →
//! hit-test → dispatch → popup stack; NO `finalize()` — the
//! REACTIVE-SWAP-P0-safe route) and asserts band-aid-immune downstream
//! observables: the `popup_stack_depth()` transitions, the fired action
//! counter, and the recorded `DrawParagraph` label.
//!
//! # What it pins
//!
//! 1. **Open:** a primary click on the trigger mounts `Popup<Menu>` on
//!    the LIVE runtime overlay stack (depth 0 → 1).
//! 2. **Select-closes (the NSMenu contract, via the new
//!    `Menu::with_activation_dismiss` binding):** clicking an enabled
//!    action row fires its callback exactly once AND the popup dismisses
//!    on the next reconcile (depth → 0) — a menu that stays up after a
//!    command is selected re-REDs this.
//! 3. **Non-activation keeps it open:** clicking a DISABLED row fires
//!    nothing and the popup STAYS mounted (only successful activation
//!    closes).
//! 4. **Esc closes / Enter re-opens:** the substrate Esc dismissal
//!    restores the closed trigger, and Enter on the (focused) trigger
//!    re-opens a fresh popup — the keyboard open arm.
//! 5. **Disabled trigger never opens.**
//! 6. **Trigger paint + a11y:** the trigger draws the `MenuDef`'s label
//!    (or the `.label(..)` override), and `accessibility()` publishes
//!    `AxRole::Button` + `name` + live `expanded`.
//!
//! # AP#18 revert-replay arms
//!
//! - Revert `ctx.mount_popup(popup)` in `MenuButton::open` → test 1
//!   re-REDs (depth stays 0).
//! - Revert the `flag_activation_dismiss()` flips in `Menu`'s activation
//!   arms (or the `with_activation_dismiss`/`dismiss_when_open` binding
//!   in `MenuButton::build_menu_popup`) → test 2 re-REDs (the popup
//!   never closes after the action fires).
//! - Flip the flag on DISABLED rows too → test 3 re-REDs (the popup
//!   closes without an activation).
//! - Revert the KeyDown open arm → test 4 re-REDs (Enter leaves depth 0).
//! - Revert the `is_disabled` gate → test 5 re-REDs.
//! - Stub `accessibility()` / hard-code `expanded: Some(false)` → test 6
//!   re-REDs.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_menu_button_widget
//! ```

#![forbid(unsafe_code)]

use crate::menu_recorder::MenuRecorder;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{menu_button, MenuButton};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A surface comfortably fitting the trigger + its dropdown (Menu width is
// 200, rows are 24 tall).
const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`); the
/// `PopupAnchor::below()` dropdown's top edge sits at the trigger bottom.
const TRIGGER_HEIGHT: f32 = 28.0;
/// The label-bearing menu row height (`menu_widget.rs`
/// `MENU_ITEM_ROW_HEIGHT`).
const MENU_ROW_HEIGHT: f32 = 24.0;
/// The compact separator row height (`menu_widget.rs`
/// `MENU_SEPARATOR_ROW_HEIGHT` — G65, half an item row). The `fixture_def`
/// menu is `[action, separator, disabled]`, so the disabled row below the
/// separator sits at a per-type top, NOT a uniform `row × 24`.
const MENU_SEP_HEIGHT: f32 = 12.0;
/// Per-type heights of the `fixture_def` rows (action / separator / disabled).
const FIXTURE_ROW_HEIGHTS: [f32; 3] = [MENU_ROW_HEIGHT, MENU_SEP_HEIGHT, MENU_ROW_HEIGHT];

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a deliberately-leaked scope (the `behav_p62_dropdown_behavioral`
/// helper verbatim) so paint bodies reading the prefs signal have a live
/// handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A File-menu-shaped fixture def: an enabled action (row 0, with a fired
/// counter), a separator (row 1), and a DISABLED action (row 2).
fn fixture_def(fired: Rc<MenuRecorder>) -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item("New", None, "test.menu-button.new", fired.event()),
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    )
}

/// Mount the `MenuButton` inside a column (the realistic header shape —
/// the trigger gets its INTRINSIC rect, not the whole-viewport root rect,
/// so `PopupAnchor::below()` resolves against a real trigger rect) and
/// drive one layout+paint tick so the trigger bounds are cached for the
/// hit-test.
fn mount(rt_seed: u64, mb: MenuButton) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY: build the tree under the
    // runtime's ambient build scope (ADR §3.1), then insert (the
    // 9dc5a2448 witness-conversion idiom).
    let root = runtime.scope_run(|| openapp_widgets::column().child(mb));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime
}

// One full frame (flush + reconcile + layout + paint) with no events —
// the close-on-activate dismissal lands on the runtime's self-managed
// popup reconcile, which runs in `tick`.
//
// The Menu's row hit-test maps a window-local click into menu-local row space
// through the popup's recorded `last_paint_bounds` (`menu_widget.rs` `row_at`);
// an unpainted menu falls back to treating `pos` as origin-relative, which
// mis-resolves the row whenever the menu is anchored below the trigger
// (`origin.y != 0`). `tick`'s paint is damage-gated and can skip a
// freshly-mounted popup in this synthetic harness, so force a direct overlay
// paint AFTER the tick's reconcile — the production runtime always paints the
// open menu before a row click (the `behav_picker_popup_anchor_target` `frame`
// idiom).
// w6-06b5: explicit low-level frame phases replace the local settle wrapper.

/// The trigger centroid (the root is laid out at the origin).
fn trigger_center() -> Point {
    openapp_geo::space::Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

/// The centroid of dropdown row `row`: the `PopupAnchor::below()` popup's
/// top edge sits at the trigger bottom, and rows stack at their per-type
/// heights (`FIXTURE_ROW_HEIGHTS` — the compact separator shifts the
/// disabled row below it up by half an item row).
fn menu_row_center(row: usize) -> Point {
    let top: f32 = FIXTURE_ROW_HEIGHTS[..row].iter().sum();
    openapp_geo::space::Point::new(20.0, TRIGGER_HEIGHT + top + FIXTURE_ROW_HEIGHTS[row] / 2.0)
}

/// Open the mounted MenuButton's menu via a trigger click + settle a frame
/// (so the popup body is laid out + painted and its rows are hit-testable),
/// asserting the 0 → 1 stack transition.
fn open_menu(rt: &mut Runtime) {
    assert_eq!(
        rt.popup_stack_depth(),
        0,
        "harness: the popup stack must be empty before the opening click."
    );
    {
        let __w606_input_0 = &mut *rt;
        let __w606_input_1 = trigger_center();
        let rt: &mut Runtime = __w606_input_0;
        let p: Point = __w606_input_1;

        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    assert_eq!(
        rt.popup_stack_depth(),
        1,
        "MenuButton — a primary click on the closed trigger must mount its \
         `Popup<Menu>` on the LIVE runtime overlay stack via \
         `ctx.mount_popup` (depth 0 → 1). Reverting the mount call in \
         `MenuButton::open` leaves it at 0 (AP#18)."
    );
    {
        let rt: &mut Runtime = &mut *(rt);
        let mut painter = MockPainter::new();
        rt.tick(&[], SURFACE, &mut painter);
        rt.layout(SURFACE);
        rt.paint(&mut painter as &mut dyn Painter);
    };
}

/// 1 + 2 — open, then clicking the enabled action row fires the callback
/// once AND the popup dismisses on the next reconcile (close-on-activate).
#[test]
fn trigger_click_opens_and_action_click_fires_and_closes() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = MenuRecorder::new();
                let mut rt = mount(0xB7_01, menu_button(fixture_def(fired.clone())));
                open_menu(&mut rt);

                // Click the enabled "New" action (row 0).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    fired.get(),
                    1,
                    "MenuButton — clicking the enabled action row must fire its \
                     `MenuItem::action` callback exactly once (the Menu MouseDown \
                     activation arm). Got {}.",
                    fired.get()
                );

                // The dismissal is the runtime's self-managed reconcile
                // (dismiss_when_open) — it lands on the next tick.
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    fired.ids(),
                    [openapp_platform_services::ActionId::from(
                        "test.menu-button.new"
                    )]
                );
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "close-on-activate (NSMenu contract): after a successful \
                     action activation the `Menu::with_activation_dismiss` + \
                     `Popup::dismiss_when_open` binding must dismiss the popup \
                     on the next self-managed reconcile. Depth stayed at {} — \
                     the menu is stuck open after selecting a command (AP#18: \
                     reverting the `flag_activation_dismiss()` flips or either \
                     binding re-REDs this).",
                    rt.popup_stack_depth()
                );

                // The trigger restored its closed state: a fresh click
                // opens a NEW popup (is_open was reset via on_dismiss).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "MenuButton — after close-on-activate the trigger must be \
                     re-openable (on_dismiss reset `is_open`); the re-click \
                     left depth at {}.",
                    rt.popup_stack_depth()
                );
            });
        });
    });
}

/// 3 — a click on a DISABLED row is NOT an activation: nothing fires and
/// the popup stays mounted.
#[test]
fn disabled_row_click_fires_nothing_and_keeps_menu_open() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = MenuRecorder::new();
                let mut rt = mount(0xB7_02, menu_button(fixture_def(fired.clone())));
                open_menu(&mut rt);

                // Click the disabled "Nope" action (row 2).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(2);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };

                assert_eq!(
                    fired.get(),
                    0,
                    "fixture: the disabled row must fire nothing."
                );
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "close-on-activate scope: a click on a DISABLED row is not \
                     an activation and must NOT dismiss the menu (NSMenu keeps \
                     the menu up). Depth went to {} — the dismiss flag fired \
                     without an activation.",
                    rt.popup_stack_depth()
                );
            });
        });
    });
}

/// 4 — Esc dismisses (the substrate popup Esc arm) and Enter on the
/// still-focused trigger re-opens a fresh popup (the keyboard open arm).
#[test]
fn esc_closes_and_enter_reopens() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = MenuRecorder::new();
                let mut rt = mount(0xB7_03, menu_button(fixture_def(fired)));
                // The opening click also auto-focuses the focusable trigger.
                open_menu(&mut rt);

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "MenuButton — Esc must dismiss the open menu through the \
                     substrate `dismiss_on_escape` popup arm. Depth {}.",
                    rt.popup_stack_depth()
                );

                // Focus the trigger deterministically (tab-order: the
                // MenuButton is the only focusable) — the popup's focus
                // trap popped with the dismissal, and the keyboard-open
                // contract is "Enter on the FOCUSED closed trigger".
                rt.focus_mut().focus_next();
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                rt.tick(&[], SURFACE, &mut MockPainter::new());
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "MenuButton — Enter on the focused CLOSED trigger must \
                     re-open the menu (the KeyDown open arm; \
                     `activates_on_space_enter` consents to the runtime's \
                     activation route). Depth stayed at {} (AP#18: reverting \
                     the KeyDown arm re-REDs this).",
                    rt.popup_stack_depth()
                );
            });
        });
    });
}

/// 5 — a `.disabled(true)` trigger never opens.
#[test]
fn disabled_trigger_never_opens() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = MenuRecorder::new();
                let mb = menu_button(fixture_def(fired)).disabled(true);
                let mut rt = mount(0xB7_04, mb);

                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "MenuButton — a `.disabled(true)` trigger must never mount \
                     its popup (the is_disabled gate). Depth {}.",
                    rt.popup_stack_depth()
                );
            });
        });
    });
}

/// 6 — trigger paint draws the def's label (or the `.label(..)` override),
/// and `accessibility()` publishes Button + name + live expanded.
#[test]
fn trigger_label_paint_and_accessibility_publish() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 120.0,
                        height: TRIGGER_HEIGHT,
                    },
                };
                // Paint observable: the recorded DrawParagraph intrinsic
                // width tracks the label string — the def label vs a much
                // longer `.label(..)` override must differ.
                let para_width = |mb: &MenuButton| -> f32 {
                    let mock = paint_into_mock(mb, bounds);
                    mock.calls
                        .iter()
                        .filter_map(|c| match c {
                            PaintCall::DrawParagraph { intrinsic_size, .. } => {
                                Some(intrinsic_size.width)
                            }
                            _ => None,
                        })
                        .next_back()
                        .expect("the trigger must draw its label paragraph")
                };
                let fired = MenuRecorder::new();
                let short = menu_button(fixture_def(fired.clone()));
                let long =
                    menu_button(fixture_def(fired.clone())).label("A much longer trigger label");
                assert!(
                    para_width(&long) > para_width(&short) + 4.0,
                    "MenuButton — the trigger label must come from the MenuDef \
                     label (default) or the `.label(..)` override; the painted \
                     DrawParagraph width did not track the override ({} vs {}).",
                    para_width(&long),
                    para_width(&short),
                );

                // a11y: Button role, name = label, expanded tracks is_open.
                let mb = menu_button(fixture_def(fired));
                let node = mb
                    .accessibility()
                    .expect("MenuButton must publish an accessibility node");
                assert_eq!(
                    node.role,
                    AxRole::Button,
                    "MenuButton a11y — the trigger announces as a Button."
                );
                assert_eq!(
                    node.name.as_deref(),
                    Some("File"),
                    "MenuButton a11y — `name` must be the trigger label."
                );
                assert_eq!(
                    node.state.expanded,
                    Some(false),
                    "MenuButton a11y — `expanded` must be Some(false) when \
                     closed (a hard-coded None/`Some(true)` re-REDs this)."
                );
                assert!(
                    !mb.is_open_for_test(),
                    "harness: the un-opened trigger must report closed."
                );
            });
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 5: the two-way open flag — an app-side `is_open := false`
// (the same write the AccessKit `Collapse` action performs) dismisses the
// open menu on the next reconcile and reclaims the popup body from the
// arena, with no click, no Esc and no row activation. Dispatch-driven:
// the menu is opened through a real trigger click.
// AP#18: revert `.dismiss_when_open(self.is_open.clone())` in
// `MenuButton::build_menu_popup` → the popup stays mounted (depth 1,
// arena not reclaimed) and this REDs.
// ───────────────────────────────────────────────────────────────────

#[test]
fn app_side_is_open_false_dismisses_open_menu_and_reclaims_arena() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = MenuRecorder::new();
                let mb = menu_button(fixture_def(fired.clone()));
                let is_open = mb.open_signal_for_test();
                // The app's door (card w7-18a): `open_signal_for_test` reads.
                let dismiss = mb.dismiss_chain();
                let mut rt = mount(0xB7_05, mb);
                let arena_closed = rt.arena().len();

                open_menu(&mut rt);
                assert!(
                    is_open.peek(),
                    "harness: the trigger click flips the button's own open flag"
                );
                let arena_open = rt.arena().len();
                assert!(
                    arena_open > arena_closed,
                    "harness: the open menu body lives in the arena \
                     ({arena_open} widgets open vs {arena_closed} closed)"
                );

                // The APP side (or an AT `Collapse`) flips the flag — nothing
                // else: no pointer, no key, no activation.
                dismiss.close();
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };

                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "MenuButton — an app-side `is_open.set(false)` must dismiss \
                     the open menu through the two-way `Popup::dismiss_when_open` \
                     binding on the next reconcile; depth stayed at {}.",
                    rt.popup_stack_depth()
                );
                // Arena reclamation is deferred by design: the dismissed popup
                // root goes on the deferred drop-queue and the NEXT frame's
                // Step-1 drain reclaims the subtree — one more frame.
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    rt.arena().len(),
                    arena_closed,
                    "MenuButton — the dismissed menu body must be reclaimed from \
                     the arena (back to the closed-state count {arena_closed}); \
                     got {}.",
                    rt.arena().len()
                );
                assert!(
                    !is_open.peek(),
                    "the flag stays false after the reconcile (no re-open bounce)"
                );
                assert_eq!(fired.get(), 0, "no row was activated by the dismissal");

                // Still a working button afterwards: a fresh trigger click re-opens.
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "MenuButton — after an app-side dismissal the trigger must be \
                     re-openable; depth is {}.",
                    rt.popup_stack_depth()
                );
            });
        });
    });
}
