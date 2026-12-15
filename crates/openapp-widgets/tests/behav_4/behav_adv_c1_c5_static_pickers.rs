//! **Adversarial-conformance card V — Static-options pickers reentrancy (C1)
//! + rapid open/close (C5).**
//!
//! Widgets in scope: `Dropdown`, `MenuButton`, `MenuBar`, `Menu`, `ColorWell`,
//! `Dialog`/`ModalDialog`. The census P2 cell:
//!
//! > Dropdown / MenuButton / MenuBar / Menu / ColorWell / Dialog × C1 + C5 —
//! > static-options picker reentrancy + rapid open/close (popup lifecycle
//! > already broadly pinned).
//!
//! Witness idiom (card V): *on_change/on_dismiss writes the driving Signal;
//! rapid open/close faster than any open animation; assert the popup stack
//! stays balanced.*
//!
//! # The two adversarial conditions
//!
//! - **C1 REENTRANCY.** The user closure a picker fires DURING dispatch
//!   (`Dropdown::select → on_change`, `ColorWell → ColorPicker::on_change`,
//!   `ModalDialog` dismissal → `on_dismiss`) writes the very `Signal` that
//!   drives the same widget — the bound `selected` / `color` value, or the
//!   `visible` gate. The write happens from inside the widget's own event
//!   handling, so it exercises the same "handler writes its own driver"
//!   reentrancy card Q pins for the boolean controls, now on the popup-hosting
//!   pickers.
//!
//! - **C5 RAPID OPEN/CLOSE.** Open then close a self-managed picker popup
//!   faster than any settle would land (no animation gap between the toggles),
//!   repeatedly. The band-aid-immune balance observable is
//!   `Runtime::popup_stack_depth()` (for the overlay pickers) /
//!   `Focus::scope_stack_depth()` (for the modal): it must never leak an entry
//!   (grow past 1), never go negative/underflow, and settle back to 0 when the
//!   picker is closed — a self-managing open/close is idempotent under
//!   repetition.
//!
//! # The oracle (documented behavior + reactive-by-design doctrine)
//!
//! For C1 the framework's reactive-by-design contract (`Signal::set` is
//! `set_write` — it overwrites the cell + marks the runtime pending; it does
//! NOT synchronously re-enter dispatch, per card Q's analysis) makes the
//! coherent post-conditions unambiguous, and `Dropdown::select` /
//! `ColorPicker` write-then-notify ordering is the documented select path
//! (`dropdown.rs:826` writes `selected` THEN calls `on_change`), so a handler
//! that re-writes the same signal is LAST-WRITE-WINS with a single fire.
//!
//! For C5 the "self-managing" popup contract (`dropdown.rs` module doc,
//! `menu_button.rs:24`, `color_picker.rs:841`) is explicit: each picker reads
//! its OWN `is_open` signal and mounts/dismisses through the LIVE runtime
//! overlay stack, and the open arm guards a double-mount (`let already_open =
//! self.is_open.peek(); ...; if !already_open { ctx.mount_popup(..) }` —
//! `dropdown.rs:1077`, `menu_button.rs open()`, `color_picker.rs:97`). So the
//! stack must stay balanced across rapid cycles.
//!
//! Every witness drives the REAL production pipeline — real three-phase
//! `Runtime::dispatch_event` / `Runtime::tick` reconcile / real `Signal`
//! writes / the production `select` path — and asserts band-aid-immune
//! observables (`popup_stack_depth()`, `scope_stack_depth()`, the bound
//! `Signal::peek()`, the handler-fire counter). No-crash is NOT the oracle:
//! each cell pins a signal-coherence or stack-balance post-condition.
//!
//! # MenuBar / Menu — why they are not standalone behavioral cells here
//!
//! `MenuBar` is a v0.1 LEAF (`menu_bar.rs:280` "Leaf widget in v0.1; v0.2 may
//! register child popup widgets"): it has NO self-managed open/close lifecycle
//! to race — its only popup-shaped use is `MenuBar::into_popup`, whose
//! mount/dismiss is owned by the HOST (a menu-bar overlay), not the widget. The
//! C1+C5 "picker reentrancy + rapid open/close" condition is therefore vacuous
//! for `MenuBar` in v0.1; those cells are recorded SKIPPED (no drivable
//! self-managed lifecycle). `Menu` is popup CONTENT, not a self-opening
//! trigger; its close-on-activate path — the only rapid open/close it
//! participates in — is exercised through `MenuButton` (cell V4), whose popup
//! IS a `Menu`.
//!
//! # Framedumps
//!
//! Owner-mandated visual evidence for the popup-lifecycle cells: cell V8
//! (`dropdown_rapid_open_close_framedump`) captures a live `HeadlessHarness`
//! `dump_png` at the three load-bearing moments (closed → open → closed-again)
//! of a rapid Dropdown open/close cycle, into
//! `…/adversarial_framedumps/V/`, alongside the harness-level
//! `open_popup_count()` balance assertions. The other cells' observables are
//! non-pixel stack-count / signal-coherence invariants (`popup_stack_depth()`,
//! `peek()`), fully captured programmatically.

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetHandle,
};
use openapp_widgets::{
    color_well, dropdown, menu_button, modal_dialog, text, ColorPicker, Dropdown, MenuButton,
    ModalDialog,
};
use openapp_widgets_testkit::count_falling_edges_with;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─────────────────────────────────────────────────────────────────────────
// Shared harness scaffolding
// ─────────────────────────────────────────────────────────────────────────

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` (the `behav_p62_dropdown_behavioral`
/// helper verbatim) so paint bodies that read the prefs signal have a live
/// handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A surface comfortably fitting a trigger + its popup body.
const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};

// One full frame with no events (flush + reconcile + layout + paint). The
// self-managed popup dismissal (`dismiss_when_open`) lands on the runtime's
// reconcile inside `tick`; the trailing direct paint forces the overlay to
// draw in this synthetic harness (the `behav_menu_button_widget::settle`
// idiom — `tick`'s paint is damage-gated and can skip a freshly-mounted
// popup).
// w6-06b5: explicit low-level frame phases replace the local settle wrapper.

/// Drive one paint pass so hit-test caches (trigger rects) are populated.
fn render(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// The picker choice type — the `T: Clone + Eq` shape `Dropdown<T>` is generic
/// over (`docs/WIDGETS.md` §12).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

/// Mount a single widget as the runtime root, laid out to `SURFACE`.
fn mount_root<W: Widget + 'static>(rt_seed: u64, w: W) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(w));
    runtime.set_root(id);
    runtime.layout(SURFACE);
    (runtime, id)
}

/// Mount a `MenuButton` inside a `column()` (its realistic header shape — the
/// trigger gets an INTRINSIC rect so `PopupAnchor::below()` resolves against a
/// real trigger rect), driving one layout+paint tick to cache the trigger
/// bounds. Mirrors `behav_menu_button_widget::mount`.
fn mount_menu_button(rt_seed: u64, mb: MenuButton) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let root = runtime.scope_run(|| openapp_widgets::column().child(mb));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    {
        let rt: &mut Runtime = &mut runtime;
        let mut painter = MockPainter::new();
        rt.tick(&[], SURFACE, &mut painter);
        rt.layout(SURFACE);
        rt.paint(&mut painter as &mut dyn Painter);
    };
    runtime
}

/// The MenuButton trigger height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// The MenuButton trigger centroid (root laid out at origin).
fn menu_trigger_center() -> Point {
    openapp_geo::space::Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

/// Borrow the topmost mounted popup's hosted `ColorPicker` (the phase7.3
/// arena-migration downcast — a mounted `Popup` drains its content into the
/// arena, reached via the popup's child id). `behav_g9_color_well` verbatim.
fn with_color_popup<R>(runtime: &Runtime, f: impl FnOnce(&ColorPicker) -> R) -> Option<R> {
    let popup_id = runtime.popup_stack_topmost_id()?.widget_id();
    // G114 — the popup content is now a composite column (an optional preset
    // strip + the "No color" row + the HSV panel), so the hosted `ColorPicker`
    // is a DESCENDANT of the mounted popup, not its first child.
    let picker_id = runtime.descendants(popup_id).into_iter().find(|id| {
        runtime
            .arena()
            .get(*id)
            .map(|w| (w as &dyn Any).is::<ColorPicker>())
            .unwrap_or(false)
    })?;
    let arena_ref = runtime.arena();
    let body = (arena_ref.get(picker_id)? as &dyn Any).downcast_ref::<ColorPicker>()?;
    Some(f(body))
}

// ════════════════════════════════════════════════════════════════════════
// Cell V1 — Dropdown × C1: on_change self-redirects the `selected` driver.
//   The production `select` path writes `selected := chosen` then invokes
//   on_change, which redirects `selected := fixed`. LAST-WRITE-WINS + single
//   fire (the RadioGroup/Dropdown reentrancy contract, card Q sibling).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dropdown_c1_on_change_self_redirect_selected_last_write_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed C so selecting option 0 (A) is a REAL change (passes the
            // re-select no-op gate `if self.selected.peek() == opt.value`).
            let selected = Signal::<Pick>::new(Pick::C);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let s = selected.clone();
            // Owner ruling #1: the redirect is an EFFECT on the SAME `selected`
            // signal the dropdown drives from — every write other than the
            // FIXED value (B) is redirected to B (registration run skipped: the
            // seed C is the pre-state, not a user selection).
            let first = Cell::new(true);
            let _redirect = openapp_signals::guarded_effect(move || {
                let v = s.get();
                if first.replace(false) {
                    return;
                }
                if v != Pick::B {
                    f.set(f.get() + 1);
                    s.set(Pick::B);
                }
            });
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            // Production `select` path (shared by the row-click + keyboard arms):
            // select option 0 (A).
            dd.select_for_test(0);
            openapp_signals::SignalRuntime::flush();

            assert_eq!(
                fires.get(),
                1,
                "card V / Dropdown C1 — the redirect effect fires exactly once (no \
                 re-entrant double-fire from the self-`selected` write). Got {}.",
                fires.get()
            );
            assert_eq!(
                selected.peek(),
                Pick::B,
                "card V / Dropdown C1 — LAST-WRITE-WINS: select() writes \
                 selected:=A; the flush runs the redirect effect, which \
                 redirects selected:=B; the effect's later write is the settled \
                 value (B). Got {:?}. If A, the reentrant self-write to the driving \
                 signal was lost.",
                selected.peek()
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V2 — Dropdown × C1 + C5 through the LIVE popup: open via a real click,
//   select through the production path whose on_change self-redirects the
//   driving signal, and assert the popup stack BALANCES back to 0 on the
//   reconcile (the self-managed `dismiss_when_open` close). Combines the C1
//   reentrancy with the C5 balance observable on the real overlay stack.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dropdown_c1_c5_live_popup_select_redirect_balances_stack() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::C);
                let fires = Rc::new(Cell::new(0u32));
                let f = fires.clone();
                let s = selected.clone();
                let first = Cell::new(true);
                let _redirect = openapp_signals::guarded_effect(move || {
                    let v = s.get();
                    if first.replace(false) {
                        return;
                    }
                    if v != Pick::B {
                        f.set(f.get() + 1);
                        s.set(Pick::B); // reentrant self-redirect
                    }
                });
                let dd = dropdown(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");

                let (mut runtime, root_id) = mount_root(0x5701, dd);
                render(&mut runtime);

                assert_eq!(
                    runtime.popup_stack_depth(),
                    0,
                    "card V / Dropdown C5 — pre-click: empty popup stack."
                );

                // Open the popup on the LIVE overlay stack (0 → 1).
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
                    runtime.popup_stack_depth(),
                    1,
                    "card V / Dropdown C5 — a trigger click mounts the popup \
                     (depth 0 → 1)."
                );

                // Select option 0 (A) through the production select path while
                // the popup is live: the retained root Dropdown drives it, the
                // redirect effect writes selected:=B at the flush, and `select`
                // flips is_open false → the reconcile tears the popup down.
                {
                    let arena_ref = runtime.arena();
                    let dd_ref = (arena_ref.get(root_id).expect("root present") as &dyn Any)
                        .downcast_ref::<Dropdown<Pick>>()
                        .expect("root is a Dropdown<Pick>");
                    dd_ref.select_for_test(0);
                }
                openapp_signals::SignalRuntime::flush();

                assert_eq!(
                    fires.get(),
                    1,
                    "card V / Dropdown C1 (live) — the redirect effect fired exactly once."
                );
                assert_eq!(
                    selected.peek(),
                    Pick::B,
                    "card V / Dropdown C1 (live) — the reentrant self-redirect (B) \
                     is the settled value even while the popup is live. Got {:?}.",
                    selected.peek()
                );

                // The self-managed dismiss reconcile lands on the next frame:
                // the stack BALANCES back to 0 (no leaked overlay entry).
                {
                    let rt: &mut Runtime = &mut runtime;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    runtime.popup_stack_depth(),
                    0,
                    "card V / Dropdown C5 — after a selection flips is_open false, \
                     the `dismiss_when_open` reconcile must dismiss the popup \
                     (depth back to 0). Stuck at {} ⇒ a leaked overlay entry.",
                    runtime.popup_stack_depth()
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V3 — Dropdown × C5: rapid open/close cycles keep the stack balanced —
//   the popup never stacks past 1, and every close settles back to 0. Drive
//   open (click) → close (Esc) faster than any settle would otherwise land,
//   repeated; the self-managing open/close is idempotent.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dropdown_c5_rapid_open_close_cycles_balanced() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let dd = dropdown(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let (mut runtime, _root) = mount_root(0x5702, dd);
                render(&mut runtime);

                let trigger = openapp_geo::space::Point::new(24.0, 14.0);

                for cycle in 0..6 {
                    assert_eq!(
                        runtime.popup_stack_depth(),
                        0,
                        "card V / Dropdown C5 — cycle {cycle} start: stack must be \
                         balanced at 0 before re-opening."
                    );

                    // Open.
                    {
                        let __w606_input_0 = &mut runtime;
                        let __w606_input_1 = trigger;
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
                        runtime.popup_stack_depth(),
                        1,
                        "card V / Dropdown C5 — cycle {cycle}: open must reach depth \
                         1, got {}.",
                        runtime.popup_stack_depth()
                    );

                    // A SECOND open-click at the trigger WHILE open must not stack
                    // a second popup: the popup outside-click arm consumes it (and
                    // the `already_open` guard would suppress a re-mount even if it
                    // reached the handle). Depth must stay ≤ 1 — never leak.
                    {
                        let __w606_input_0 = &mut runtime;
                        let __w606_input_1 = trigger;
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
                    assert!(
                        runtime.popup_stack_depth() <= 1,
                        "card V / Dropdown C5 — cycle {cycle}: a re-click while open \
                         must NEVER stack a second overlay (depth {} > 1 ⇒ a \
                         double-mount leak).",
                        runtime.popup_stack_depth()
                    );

                    // Close via Escape; the reconcile settles the stack to 0.
                    {
                        let __w606_input_0 = &mut runtime;
                        let rt: &mut Runtime = __w606_input_0;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Escape,
                                modifiers: Modifiers::NONE,
                                repeat: false,
                            }
                            .build(),
                        );
                    };
                    {
                        let rt: &mut Runtime = &mut runtime;
                        let mut painter = MockPainter::new();
                        rt.tick(&[], SURFACE, &mut painter);
                        rt.layout(SURFACE);
                        rt.paint(&mut painter as &mut dyn Painter);
                    };
                    assert_eq!(
                        runtime.popup_stack_depth(),
                        0,
                        "card V / Dropdown C5 — cycle {cycle}: Escape must dismiss \
                         the popup; depth stuck at {}.",
                        runtime.popup_stack_depth()
                    );
                }
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V4 — MenuButton × C5: rapid open/close cycles keep the popup stack
//   balanced (open ↔ close via the trigger toggle + Esc). The popup IS a
//   `Menu`, so this transitively exercises Menu's close-on-activate lifecycle
//   under repetition.
// ════════════════════════════════════════════════════════════════════════

fn menu_fixture() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_4.behav_adv_c1_c5_static_pickers.rs:508", openapp_signals::Event::new()),
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    )
}

#[test]
fn menu_button_c5_rapid_open_close_cycles_balanced() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut rt = mount_menu_button(0x5703, menu_button(menu_fixture()));

                for cycle in 0..6 {
                    assert_eq!(
                        rt.popup_stack_depth(),
                        0,
                        "card V / MenuButton C5 — cycle {cycle} start: balanced at 0."
                    );

                    // Open via the trigger click (0 → 1).
                    {
                        let __w606_input_0 = &mut rt;
                        let __w606_input_1 = menu_trigger_center();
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
                        "card V / MenuButton C5 — cycle {cycle}: trigger click opens \
                         (depth 0 → 1), got {}.",
                        rt.popup_stack_depth()
                    );
                    {
                        let rt: &mut Runtime = &mut rt;
                        let mut painter = MockPainter::new();
                        rt.tick(&[], SURFACE, &mut painter);
                        rt.layout(SURFACE);
                        rt.paint(&mut painter as &mut dyn Painter);
                    };

                    // A second trigger press while open is consumed by the popup
                    // outside-click arm (menu_button.rs handle doc) — it must not
                    // stack a second menu.
                    {
                        let __w606_input_0 = &mut rt;
                        let __w606_input_1 = menu_trigger_center();
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;

                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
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
                    assert!(
                        rt.popup_stack_depth() <= 1,
                        "card V / MenuButton C5 — cycle {cycle}: a press while open \
                         must NEVER stack a second menu (depth {} > 1).",
                        rt.popup_stack_depth()
                    );

                    // Force closed via Escape so the cycle ends balanced regardless
                    // of whether the press-while-open already dismissed it.
                    {
                        let __w606_input_0 = &mut rt;
                        let rt: &mut Runtime = __w606_input_0;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Escape,
                                modifiers: Modifiers::NONE,
                                repeat: false,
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
                        rt.popup_stack_depth(),
                        0,
                        "card V / MenuButton C5 — cycle {cycle}: the menu must be \
                         closed at cycle end; depth stuck at {}.",
                        rt.popup_stack_depth()
                    );
                }
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V5 — ColorWell × C1: the hosted picker's on_change self-redirects the
//   driving `color` signal. A drag in the live panel writes `color := dragged`
//   then invokes the well's on_change (shared into the picker), which redirects
//   `color := fixed`. LAST-WRITE-WINS; the popup stays open (color-popover
//   semantics — balance holds at 1, a drag does not dismiss).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn color_well_c1_on_change_self_redirect_color_last_write_wins() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // A saturated cyan seed; the redirect target is a distinct fixed
                // magenta so LAST-WRITE-WINS is observable (fixed != seed AND
                // fixed != whatever the drag alone would produce).
                let seed = Color::from_hsv(180.0, 1.0, 1.0, 1.0);
                let fixed = Color::rgb(0xC0, 0x20, 0x80);
                // G114 — the well binds `Signal<Option<Color>>`; a hue drag on
                // the hosted panel settles the model at `Some(hue)` (through the
                // well's bridge), which the redirect below observes.
                let color = Signal::new(Some(seed));
                let fires = Rc::new(Cell::new(0u32));

                let f = fires.clone();
                let c = color.clone();
                // Owner ruling #1: the redirect is an EFFECT on the shared
                // `color` signal — any write that is not the fixed magenta is
                // redirected to it (registration run skipped: the seed is the
                // pre-state, not a drag).
                let first = Cell::new(true);
                let _redirect = openapp_signals::guarded_effect(move || {
                    let v = c.get();
                    if first.replace(false) {
                        return;
                    }
                    if v != Some(fixed) {
                        f.set(f.get() + 1);
                        c.set(Some(fixed)); // reentrant self-redirect of the driving signal
                    }
                });
                let well = color_well(color.clone());

                let (mut runtime, root_id) = mount_root(0x5704, well);
                render(&mut runtime);

                // Open the panel via a swatch click.
                let swatch = {
                    let arena_ref = runtime.arena();
                    let w = (arena_ref.get(root_id).expect("root present") as &dyn Any)
                        .downcast_ref::<openapp_widgets::ColorWell>()
                        .expect("root is a ColorWell");
                    let r = w
                        .trigger_bounds_for_test()
                        .expect("swatch trigger_bounds populated after paint");
                    openapp_geo::space::Point::new(
                        r.origin.x + r.size.width * 0.5,
                        r.origin.y + r.size.height * 0.5,
                    )
                };
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = swatch;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                };
                runtime.flush_signals();
                runtime.layout(SURFACE);
                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "card V / ColorWell C1 — swatch click opens the color panel \
                     (depth 0 → 1)."
                );

                // Paint the overlay so the hosted picker populates its hue rect.
                render(&mut runtime);

                let hue_rect = with_color_popup(&runtime, |p| p.hue_rect_for_test())
                    .expect("card V / ColorWell C1 — a Popup<ColorPicker> is mounted");
                assert!(
                    hue_rect.size.width > 1.0 && hue_rect.size.height > 1.0,
                    "card V / ColorWell C1 — the hosted picker must have painted a \
                     non-degenerate hue_rect; got {hue_rect:?}"
                );

                // Drag the hue strip through the SAME production path the pointer
                // arm uses → writes color; the redirect effect observes it at
                // the flush.
                let drag_to = openapp_geo::space::Point::new(
                    hue_rect.origin.x + hue_rect.size.width * 0.95,
                    hue_rect.origin.y + hue_rect.size.height * 0.5,
                );
                with_color_popup(&runtime, |p| p.drag_hue_to_for_test(drag_to))
                    .expect("card V / ColorWell C1 — drive the hue drag");
                openapp_signals::SignalRuntime::flush();

                assert_eq!(
                    fires.get(),
                    1,
                    "card V / ColorWell C1 — the redirect effect fired exactly once \
                     on the drag (no re-entrant double-fire). Got {}.",
                    fires.get()
                );
                assert_eq!(
                    color.peek(),
                    Some(fixed),
                    "card V / ColorWell C1 — LAST-WRITE-WINS: the drag writes the \
                     shared color, then the redirect effect writes it to the \
                     fixed magenta; the effect's later write is the settled value. \
                     Got {:?}. If it equals the dragged hue, the reentrant \
                     self-write was lost.",
                    color.peek()
                );
                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "card V / ColorWell C1 — a drag must NOT dismiss the color \
                     popover (color-popover semantics): the stack stays balanced at \
                     1 through the reentrant write. Got {}.",
                    runtime.popup_stack_depth()
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V6 — ColorWell × C5: rapid open/close cycles keep the popup stack
//   balanced (swatch click open → Escape close, repeated). A color-popover
//   stays open through drags, so the ONLY close is an outside-click / Escape —
//   the balance observable is that each Escape settles the stack to 0 and no
//   re-open leaks a second panel.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn color_well_c5_rapid_open_close_cycles_balanced() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
                let well = color_well(color.clone());
                let (mut runtime, root_id) = mount_root(0x5705, well);
                render(&mut runtime);

                let swatch = {
                    let arena_ref = runtime.arena();
                    let w = (arena_ref.get(root_id).expect("root present") as &dyn Any)
                        .downcast_ref::<openapp_widgets::ColorWell>()
                        .expect("root is a ColorWell");
                    let r = w
                        .trigger_bounds_for_test()
                        .expect("swatch trigger_bounds populated after paint");
                    openapp_geo::space::Point::new(
                        r.origin.x + r.size.width * 0.5,
                        r.origin.y + r.size.height * 0.5,
                    )
                };

                for cycle in 0..6 {
                    assert_eq!(
                        runtime.popup_stack_depth(),
                        0,
                        "card V / ColorWell C5 — cycle {cycle} start: balanced at 0."
                    );

                    {
                        let __w606_input_0 = &mut runtime;
                        let __w606_input_1 = swatch;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;

                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                    };
                    runtime.flush_signals();
                    runtime.layout(SURFACE);
                    assert_eq!(
                        runtime.popup_stack_depth(),
                        1,
                        "card V / ColorWell C5 — cycle {cycle}: swatch click opens \
                         (depth 0 → 1), got {}.",
                        runtime.popup_stack_depth()
                    );
                    render(&mut runtime);

                    // A second swatch press while open: the outside-click arm /
                    // `already_open` guard must prevent a second panel.
                    {
                        let __w606_input_0 = &mut runtime;
                        let __w606_input_1 = swatch;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;

                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                    };
                    {
                        let rt: &mut Runtime = &mut runtime;
                        let mut painter = MockPainter::new();
                        rt.tick(&[], SURFACE, &mut painter);
                        rt.layout(SURFACE);
                        rt.paint(&mut painter as &mut dyn Painter);
                    };
                    assert!(
                        runtime.popup_stack_depth() <= 1,
                        "card V / ColorWell C5 — cycle {cycle}: a re-press while open \
                         must NEVER stack a second panel (depth {} > 1).",
                        runtime.popup_stack_depth()
                    );

                    {
                        let __w606_input_0 = &mut runtime;
                        let rt: &mut Runtime = __w606_input_0;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Escape,
                                modifiers: Modifiers::NONE,
                                repeat: false,
                            }
                            .build(),
                        );
                    };
                    {
                        let rt: &mut Runtime = &mut runtime;
                        let mut painter = MockPainter::new();
                        rt.tick(&[], SURFACE, &mut painter);
                        rt.layout(SURFACE);
                        rt.paint(&mut painter as &mut dyn Painter);
                    };
                    assert_eq!(
                        runtime.popup_stack_depth(),
                        0,
                        "card V / ColorWell C5 — cycle {cycle}: Escape must dismiss \
                         the panel; depth stuck at {}.",
                        runtime.popup_stack_depth()
                    );
                }
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ModalDialog harness (mirrors behav_adv_c3_c2_dialog_toast_adversity_dialogs)
// ════════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn dialog_tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

/// A focusable leaf under the scrim (the pre-dialog focus owner).
struct FocusLeaf;
impl Renderable for FocusLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "FocusLeaf"
    }
}

/// Structural root overlapping children at the full viewport (verbatim the
/// pinned dialog-lifecycle `OverlapRoot`).
struct OverlapRoot {
    ids: Vec<WidgetId>,
}
impl Renderable for OverlapRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OverlapRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OverlapRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|id| StructuralChildPlacement::new(*id, rect))
                .collect(),
        ))
    }
}

// ════════════════════════════════════════════════════════════════════════
// Cell V7 — ModalDialog × C5: rapid `visible` flips faster than any settle,
//   then one reconcile — the modal focus-scope stack BALANCES to the FINAL
//   visible value (0 or 1), never leaking a scope per flip. The band-aid-immune
//   observable is `scope_stack_depth()` (the modal's balance analog of
//   `popup_stack_depth`).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn modal_dialog_c5_rapid_visible_flips_settle_balanced() {
    on_main(|| {
        let visible = Signal::<bool>::new(false);
        let dialog: ModalDialog;
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5706).unwrap()));
        dialog = runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (keep_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![keep_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(keep_id));

        // Baseline: hidden, no trap scope.
        dialog_tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "card V / ModalDialog C5 — baseline hidden: no focus-trap scope."
        );

        // Rapid flips ending TRUE (odd count of true-terminal), NO tick between —
        // faster than any settle would land.
        for _ in 0..8 {
            visible.set(true);
            visible.set(false);
        }
        visible.set(true);
        dialog_tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "card V / ModalDialog C5 — after rapid flips ending TRUE, one reconcile \
             must settle to EXACTLY ONE trap scope (the mount is idempotent — it \
             does not push a scope per flip). Got {}.",
            runtime.focus().scope_stack_depth()
        );

        // Rapid flips ending FALSE — must settle back to 0 (no leaked scope).
        for _ in 0..8 {
            visible.set(false);
            visible.set(true);
        }
        visible.set(false);
        dialog_tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "card V / ModalDialog C5 — after rapid flips ending FALSE, the trap \
             scope must be popped exactly once (balanced to 0). Got {} ⇒ a leaked \
             focus scope from the rapid toggling.",
            runtime.focus().scope_stack_depth()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V8 — ModalDialog × C1: on_dismiss self-writes the driving `visible`
//   signal (a re-show "veto"). When the dialog unmounts it fires on_dismiss,
//   which writes visible:=true. NO_SPEC (WIDGETS.md documents no on_dismiss-
//   reentrancy clause) → assert the most defensible coherent behavior: the
//   reentrant write LANDS (visible.peek()==true), no panic through the
//   teardown, the scope stack never leaks (bounded ≤ 1), and — since `visible`
//   is the documented SSOT the layout body re-reads — a subsequent reconcile
//   settles COHERENTLY with the live signal (re-mounted, scope depth 1).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn modal_dialog_c1_on_dismiss_self_writes_visible_is_coherent() {
    on_main(|| {
        let visible = Signal::<bool>::new(false);
        let v = visible.clone();
        // Owner ruling #1: the close notification is `visible`'s falling edge;
        // the observer re-writes the driving signal from inside its own edge
        // handling (the "veto / re-show").
        let dismisses = count_falling_edges_with(&visible, move || {
            v.set(true);
        });

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5707).unwrap()));
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));

        let (keep_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![keep_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(keep_id));

        // Open.
        visible.set(true);
        dialog_tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "card V / ModalDialog C1 — the dialog is open (one trap scope) before \
             the adversarial dismiss."
        );

        // Trigger the dismissal through the DOCUMENTED dismiss path that fires
        // on_dismiss: the runtime's Esc arm (dialog.rs:865 "Esc key while
        // topmost AND dismiss_on_escape == true → sets visible.set(false); fires
        // on_dismiss"). The runtime dismiss closure sets visible:=false THEN
        // invokes on_dismiss, which re-writes visible:=true (the reentrant
        // self-write). A bare `visible.set(false)` uses the unmount path, which
        // pops the scope WITHOUT firing on_dismiss — so it would never exercise
        // the reentrancy; the Esc path is the one that fires the handler.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        dialog_tick(&mut runtime);

        assert!(
            dismisses.get() >= 1,
            "card V / ModalDialog C1 — `visible` must have fallen on the Esc \
             dismissal (the runtime dialog-dismiss arm). Got {} edges.",
            dismisses.get()
        );
        assert!(
            visible.peek(),
            "card V / ModalDialog C1 — the reentrant falling-edge self-write to the \
             driving `visible` signal LANDS (peek()==true). If false, the write \
             inside the dismissal path was lost / swallowed."
        );
        assert!(
            runtime.focus().scope_stack_depth() <= 1,
            "card V / ModalDialog C1 — the scope stack must stay bounded (≤ 1) \
             through the reentrant dismiss — never leak a scope per re-show. Got {}.",
            runtime.focus().scope_stack_depth()
        );

        // A subsequent reconcile settles COHERENTLY with the SSOT `visible`
        // (which the edge observer re-wrote true): the layout body re-reads it and
        // re-mounts. The invariant is signal↔scope coherence, not a specific
        // count of intermediate transitions.
        dialog_tick(&mut runtime);
        let depth = runtime.focus().scope_stack_depth();
        assert_eq!(
            depth,
            usize::from(visible.peek()),
            "card V / ModalDialog C1 — after the reentrant re-show settles, the trap \
             scope depth must be COHERENT with the live `visible` SSOT \
             (visible={} ⇒ depth {}). Got depth {} — a divergence between the \
             signal and the mounted scope is an incoherent settle.",
            visible.peek(),
            usize::from(visible.peek()),
            depth
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell V9 — FRAMEDUMP (owner-mandated visual evidence): a live HeadlessHarness
//   captures a rapid Dropdown open/close cycle at three moments (closed → open
//   → closed-again), alongside the harness `open_popup_count()` balance
//   assertions. One live harness per test (nextest isolates each #[test]).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dropdown_rapid_open_close_framedump() {
    use openapp_widget::WidgetApp;

    on_main(|| {
        let dump_dir = openapp_platform::headless::dump_dir("adversarial_framedumps/V");
        let _ = std::fs::create_dir_all(&dump_dir);

        let selected = Signal::<Pick>::new(Pick::A);
        let sel_root = selected;
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                dropdown(sel_root)
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie"),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // (1) Closed.
        assert_eq!(
            h.open_popup_count(),
            0,
            "card V / framedump — pre-open: no popup."
        );
        let p_closed = dump_dir.join("dropdown_1_closed/frame.png");
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/V/dropdown_1_closed")
            .expect("scenario dump");

        // (2) Open via a click near the trigger (dropdown fills the window; the
        // trigger occupies the top strip).
        let _ = h.click_at(openapp_geo::space::Point::new(24.0, 14.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.open_popup_count(),
            1,
            "card V / framedump — a trigger click opens exactly one popup \
             (open_popup_count 0 → 1). Got {}.",
            h.open_popup_count()
        );
        let p_open = dump_dir.join("dropdown_2_open/frame.png");
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/V/dropdown_2_open")
            .expect("scenario dump");

        // (3) Rapid close via Escape — the stack balances back to 0.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.open_popup_count(),
            0,
            "card V / framedump — Escape dismisses the popup (open_popup_count \
             back to 0, balanced). Got {}.",
            h.open_popup_count()
        );
        let p_closed_again = dump_dir.join("dropdown_3_closed_again/frame.png");
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/V/dropdown_3_closed_again")
            .expect("scenario dump");

        for p in [&p_closed, &p_open, &p_closed_again] {
            let meta = std::fs::metadata(p)
                .unwrap_or_else(|e| panic!("framedump not written {}: {e}", p.display()));
            assert!(
                meta.len() > 0,
                "card V / framedump — empty PNG at {}",
                p.display()
            );
        }
    });
}
