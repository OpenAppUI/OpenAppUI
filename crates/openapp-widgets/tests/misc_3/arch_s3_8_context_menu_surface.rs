//! ARCH §3.8 — Context-menu surface: deeper behavioural coverage of the
//! in-canvas `Menu` / `ContextMenuWidget` path. Both formerly-`INTENTIONAL
//! RED` gaps (submenu cascade activation + in-menu accelerator-key routing)
//! now SHIP and are pinned GREEN here, with edge-case arms guarding the
//! accelerator router's contract boundaries.
//!
//! # Why this file exists
//!
//! The existing context-menu tests cover:
//!   - `context_menu_default_evaluation.rs` — the `DefaultTextContextMenu`
//!     entry-vec SHAPE (which rows show for which state).
//!   - `seam_gate_13_*` / `seam_p4_8_red_contextmenu_entry_action_runs.rs`
//!     — the Entry-12 FnOnce-on-MOUSE-select path (now GREEN: P4.8.3 wired
//!     `act(ctx)` at `menu_widget.rs:292`).
//!   - `runtime_dispatch_routing.rs::pal_4_*` — keyboard Arrow/Enter, but
//!     for `CommandPalette`, NOT the in-canvas `Menu` widget.
//!
//! UNCOVERED at HEAD (this file adds GREEN coverage):
//!   - `Menu::handle` MouseDown over a *disabled* `Action` row → inert.
//!   - `Menu::handle` KEYBOARD nav (`ArrowDown`/`ArrowUp` → `highlighted`,
//!     skipping `Separator` rows) — the `Menu` widget's own keyboard model,
//!     distinct from CommandPalette's `selected_index`.
//!   - `Menu::handle` `Enter` → `activate_highlighted` → fires the entry's
//!     `FnOnce(&mut EventCtx)` (the KEYBOARD half of Entry-12; the existing
//!     witnesses only drive the MOUSE half).
//!   - `ContextMenuWidget::open_at` carrier shares the one-shot cell with
//!     the prototype so the FnOnce is consumed-once across copies.
//!
//! NOW SHIPPING — IN-MENU ACCELERATOR-KEY ROUTING (formerly INTENTIONAL
//! RED). `Menu::handle`'s KeyDown accelerator arm (`Menu::try_accelerator`,
//! menu_widget.rs) fires an ENABLED row whose accelerator equals a
//! cmd/ctrl-modified chord — through the same channel precedence as the
//! MouseDown / Enter arms (the entry `FnOnce` carrier first, then
//! typed activation; `Command` → `run_action`). `Predefined` roles are SKIPPED
//! so their ⌘C/⌘V keep flowing to the focused editor. Pinned GREEN below by
//! `red_pressing_entry_accelerator_fires_action` (name kept for history)
//! plus the four edge-case arms (disabled-row no-op / non-matching chord
//! Ignored / plain-key still routes to Arrow-nav / carrier FnOnce fires).
//!
//! GREENED by the v0.2 submenu cascade (menu_widget.rs `Menu::open_submenu`):
//!   - Submenu cascade activation — clicking a `MenuItem::Submenu` row now
//!     mounts the child `Popup<Menu>` and consumes the gesture; the witness
//!     below (`red_submenu_row_click_opens_child_or_is_consumed`, name kept
//!     for history) pins the CONSUMED contract. The through-runtime cascade
//!     coverage lives in `behav_s3_8_submenu_cascade.rs`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use openapp_platform::{Key, Modifiers, Shortcut};

use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::ActionId;
use openapp_widgets::Menu;

use crate::live_context_menu;
#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;
use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

// Card `w6-05b1`: was `const ROW_HEIGHT: f32 = 24.0` and `fn row_center_y` —
// the assumed pitch of a detached `Menu::handle` press; presses go through a
// runtime (`MenuOnARuntime::press_row`) now.

/// Build a fresh legacy 4-arg `EventCtx` (the same constructor the
/// combobox / text-field seam tests + the Entry-12 witnesses use; mirrors
/// what `Runtime::dispatch_event` synthesizes). Returns owned backing
/// storage the caller must keep alive alongside the borrow.
fn with_event_ctx<R>(f: impl FnOnce(&mut EventCtx<'_>) -> R) -> R {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    f(&mut ectx)
}

/// Install an en-US `FluentTranslator` over this crate's per-crate catalog
/// (`crates/openapp-widgets/i18n/`) so the `tr!`-routed default-menu labels
/// ("Cut"/"Copy"/"Paste"/"Select All") resolve to their English source
/// strings instead of the bare `context-menu-*` keys.
///
/// Post-`p5i18n-15` migration the `DefaultTextContextMenu` labels resolve
/// through `openapp_i18n::tr!` (`context_menu.rs:275-322`); with no
/// translator installed `missing_key_fallback` returns the bare key. The
/// translator slot is `thread_local!` and captures the install thread, so
/// it MUST be installed INSIDE the `on_main` worker-thread closure (mirrors
/// the in-crate idiom at `context_menu.rs:359`).
fn install_en_us_widgets_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

// ═══════════════════════════════════════════════════════════════════════
//  GREEN coverage — currently-working but previously-untested surface
// ═══════════════════════════════════════════════════════════════════════

/// Clicking a *disabled* `MenuItem::Action` row must NOT fire its
/// typed activation and must NOT be `Handled` (the click falls through). Pins
/// the `if *enabled` guard in `Menu::handle` (menu_widget.rs ~:361).
#[test]
fn disabled_action_row_click_is_inert_and_ignored() {
    on_main(|| {
        let fired = Arc::new(AtomicBool::new(false));
        let items = vec![MenuItem::item(
            "Paste",
            None,
            "u48.literal.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:125",
            {
                let __u48_callback = {
                    let fired = Arc::clone(&fired);
                    std::rc::Rc::new(move || fired.store(true, Ordering::SeqCst))
                };
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            },
        )
        .enabled(false)];
        // An enabled row below it proves the presses reach the menu (the
        // arm is not vacuous).
        let probe = Arc::new(AtomicBool::new(false));
        let mut items = items;
        items.push({
        let __u48_label = "Probe";
        let __u48_shortcut = None;
        let __u48_callback = {
            let probe = Arc::clone(&probe);
            move || probe.store(true, Ordering::SeqCst)
        };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:138", __u48_sink)
    });
        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the press
        // goes through a runtime holding the menu as a popup
        // (`MenuOnARuntime`), with the pointer moved onto the row first.
        let mut m = MenuOnARuntime::mount(
            3_3001,
            Menu::new(items),
            menu_on_a_runtime::Point::new(0.0, 0.0),
        );
        let at = m.row_center(0);
        let result = runtime_input::press(&mut m.rt, at).down;

        assert!(
            !fired.load(Ordering::SeqCst),
            "disabled Action row must NOT invoke on_select on click"
        );
        assert_eq!(
            result,
            EventResult::Ignored,
            "click on a disabled row falls through (not Handled) so a \
             background widget could still see it"
        );
        let at = m.row_center(1);
        let _ = runtime_input::press(&mut m.rt, at).down;
        assert!(
            probe.load(Ordering::SeqCst),
            "precondition: a press on the enabled row below fires it"
        );
    });
}

/// Clicking BELOW the last row (an out-of-range row index) is inert. Pins
/// the `self.items.get(row)` bounds check — a click past the painted body
/// must not panic or fire a phantom action.
#[test]
fn click_below_last_row_is_inert() {
    on_main(|| {
        let fired = Arc::new(AtomicBool::new(false));
        let items = vec![{
            let __u48_label = "Only";
            let __u48_shortcut = None;
            let __u48_callback = {
                let fired = Arc::clone(&fired);
                move || fired.store(true, Ordering::SeqCst)
            };
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:174", __u48_sink)
        }];
        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the press
        // goes through a runtime holding the menu as a popup
        // (`MenuOnARuntime`), with the pointer moved onto the row first.
        // Far past the single row (five row pitches below its centre).
        let mut m = MenuOnARuntime::mount(
            3_3002,
            Menu::new(items),
            menu_on_a_runtime::Point::new(0.0, 0.0),
        );
        let row0 = m.row_center(0);
        let bounds = m.bounds();
        let below = menu_on_a_runtime::Point::new(row0.x, row0.y + 5.0 * bounds.size.height);
        assert!(
            below.y > bounds.origin.y + bounds.size.height,
            "precondition: the press lies past the menu's rows"
        );
        let _ = runtime_input::press(&mut m.rt, below);
        m.frame();

        assert!(
            !fired.load(Ordering::SeqCst),
            "click past the last row must not fire any action"
        );
        // Through the runtime the press lands outside the menu: the menu never
        // takes it — it is the popup's
        // outside click, which dismisses it.
        assert_eq!(
            m.rt.popup_stack_depth(),
            0,
            "a press past the rows is an outside click, not a row"
        );
        // The same menu, pressed on its row, fires (the arm is not vacuous).
        let probe = Arc::new(AtomicBool::new(false));
        let mut p = MenuOnARuntime::mount(
            3_3003,
            Menu::new(vec![{
                let __u48_label = "Only";
                let __u48_shortcut = None;
                let __u48_callback = {
                    let probe = Arc::clone(&probe);
                    move || probe.store(true, Ordering::SeqCst)
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:202", __u48_sink)
            }]),
            menu_on_a_runtime::Point::new(0.0, 0.0),
        );
        let at = p.row_center(0);
        let _ = runtime_input::press(&mut p.rt, at).down;
        assert!(
            probe.load(Ordering::SeqCst),
            "precondition: a press on the row fires it"
        );
    });
}

/// `Menu` keyboard nav: ArrowDown highlights the first SELECTABLE row and
/// SKIPS a leading `Separator`; a second ArrowDown advances past a
/// disabled row to the next enabled `Action`; ArrowUp walks back. This is
/// the in-canvas `Menu` widget's own `highlighted` model (NOT
/// CommandPalette's `selected_index`, which is what the existing
/// `runtime_dispatch_routing.rs::pal_4_*` covers).
#[test]
fn menu_arrow_nav_skips_separator_and_disabled_rows() {
    on_main(|| {
        // rows: 0=Separator, 1=Action(enabled), 2=Action(disabled),
        //       3=Action(enabled)
        let items = vec![
            MenuItem::separator(),
            MenuItem::item("Cut", None, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:225", openapp_signals::Event::new()),
            MenuItem::item("Copy", None, "u48.literal.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:257", {
                let __u48_callback = std::rc::Rc::new(|| {});
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            }).enabled(false),
            MenuItem::item("Paste", None, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:235", openapp_signals::Event::new()),
        ];
        let mut menu = Menu::new(items);
        let _geo = common::prepare_widget_geometry(
            &mut menu,
            openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 4096.0),
        );

        assert_eq!(
            menu.highlighted_for_test(),
            None,
            "no highlight before the first Arrow key"
        );

        // ArrowDown → first selectable row is index 1 (Cut), skipping the
        // separator at 0.
        let r = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(r, EventResult::Handled, "ArrowDown is consumed by the menu");
        assert_eq!(
            menu.highlighted_for_test(),
            Some(1),
            "ArrowDown skips the leading Separator → highlights row 1 (Cut)"
        );

        // ArrowDown again → row 3 (Paste), skipping the disabled Copy at 2.
        let _ = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            menu.highlighted_for_test(),
            Some(3),
            "ArrowDown skips the disabled Action at 2 → highlights row 3 (Paste)"
        );

        // ArrowDown at the last selectable row CLAMPS (NSMenu semantics).
        let r = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            menu.highlighted_for_test(),
            Some(3),
            "ArrowDown clamps at the last selectable row"
        );
        assert_eq!(
            r,
            EventResult::Handled,
            "ArrowDown is consumed even when clamped (key not passed to background)"
        );

        // ArrowUp walks back to row 1 (skipping disabled 2).
        let _ = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            menu.highlighted_for_test(),
            Some(1),
            "ArrowUp skips the disabled Action → back to row 1 (Cut)"
        );
    });
}

/// `Menu` `Enter` → `activate_highlighted` fires the ENTRY's
/// `FnOnce(&mut EventCtx)` (the KEYBOARD half of Entry-12). The existing
/// Entry-12 witnesses only drive the MOUSE arm; this pins that the
/// keyboard activation arm threads the same FnOnce sink.
#[test]
fn menu_enter_activates_highlighted_entry_fnonce() {
    on_main(|| {
        // p5i18n-15: default-menu labels resolve through `tr!`; install the
        // en-US translator on this worker thread so the `entries[1].label`
        // fixture-precondition resolves to "Copy" (not the bare key).
        install_en_us_widgets_translator();
        let (body, activated) = live_context_menu::default_edit_rows();
        let entries = body.items();
        assert_eq!(entries.len(), 2, "fixture: [Cut, Copy]");
        assert_eq!(live_context_menu::labels(&body)[1], "Copy");

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });
        let body = &body;
        let geo = openapp_signals::Signal::new(Some(openapp_geo::space::Rect::new(
            0.0, 0.0, 400.0, 4096.0,
        )));
        body.bind_committed_bounds_for_test(&geo);

        // ArrowDown ×2 → highlight row 1 (Copy).
        let _ = with_event_ctx(|ecx| {
            body.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        let _ = with_event_ctx(|ecx| {
            body.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            body.highlighted_for_test(),
            Some(1),
            "two ArrowDowns highlight the Copy row"
        );

        // Enter → activate_highlighted → run the Copy entry's FnOnce.
        let r = with_event_ctx(|ecx| {
            body.handle(ecx, &{
                let __w606_input_0 = Key::Enter;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "Enter over a highlighted enabled row is Handled"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.copy")],
            "ARCH §3.8 / A6-15: the select (click / Enter / accelerator) must fire the \
             row's ActionId through the ONE `activated()` event (rows are data; \
             `lower_entry` wires typed activation to the sink). AP#18: revert the arm → \
             nothing fires → RED."
        );
    });
}

/// `ContextMenuWidget::open_at` builds a FRESH `Popup<Menu>` per call but
/// shares the SAME `Rc` one-shot cells with the prototype `popup()` body.
/// Firing the entry through the prototype must consume the FnOnce so the
/// open_at-mounted copy sees it already taken (one-shot across copies).
/// Pins the `Rc`-shared `entry_actions` contract in `from_entries` /
/// `open_at` (menu_widget.rs ~:613 / ~:702).
#[test]
fn every_select_fires_the_row_id_exactly_once_per_select() {
    on_main(|| {
        // p5i18n-15: default-menu labels resolve through `tr!`; install the
        // en-US translator on this worker thread so the `entries[0].label`
        // fixture-precondition resolves to "Cut" (not the bare key).
        install_en_us_widgets_translator();
        let (body, activated) = live_context_menu::default_edit_rows();
        assert_eq!(live_context_menu::labels(&body)[0], "Cut");

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });

        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the press
        // goes through a runtime holding the menu as a popup
        // (`MenuOnARuntime`), with the pointer moved onto the row first.
        let mut m = MenuOnARuntime::mount_popup(3_3004, openapp_widget::Popup::new(body));
        // Fire Cut (row 0) once.
        let at = m.row_center(0);
        let r = runtime_input::press(&mut m.rt, at).down;
        assert_eq!(r, EventResult::Handled);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.cut")],
            "first select fires the Cut row's ActionId exactly once"
        );

        // Fire Cut AGAIN on the same mounted menu.
        let at = m.row_center(0);
        let _ = runtime_input::press(&mut m.rt, at).down;
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().len(),
            2,
            "A6-15: a data row is not one-shot — every select fires exactly one \
             activation (the popup's close-on-activate ends the open, not the row)"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  FORMERLY INTENTIONAL RED — now-shipping context-menu surface
//  (submenu cascade + in-menu accelerator routing; test names keep their
//  historical `red_` prefix for git-archaeology continuity)
// ═══════════════════════════════════════════════════════════════════════

/// GREEN — SUBMENU CASCADE ACTIVATION (v0.2, formerly INTENTIONAL RED).
///
/// Pins the canonical submenu-row contract: activating a
/// `MenuItem::Submenu` row is a menu-internal gesture — CONSUMED by the
/// menu (it opens the child `Popup<Menu>`), never passed through as
/// `Ignored` to a background widget. `Menu::handle`'s MouseDown Submenu
/// arm routes to `Menu::open_submenu` (menu_widget.rs), which mounts the
/// child anchored at the row's right edge via `EventCtx::mount_popup`.
///
/// This test drives the legacy 4-arg `EventCtx` (no popup-mount queue),
/// so the mounted child is dropped by `mount_popup`'s legacy no-op path —
/// the CONSUMED half of the contract is what's pinned here. The
/// through-runtime "child actually lands on the popup stack" half (plus
/// swap / keyboard / cascade-dismiss coverage) lives in
/// `behav_s3_8_submenu_cascade.rs`. Test name keeps its historical `red_`
/// prefix for git-archaeology continuity.
#[test]
fn red_submenu_row_click_opens_child_or_is_consumed() {
    on_main(|| {
        let leaf_fired = Arc::new(AtomicBool::new(false));
        let sub = MenuDef::new(
            "More",
            vec![{
                let __u48_label = "Deep";
                let __u48_shortcut = None;
                let __u48_callback = {
                    let leaf_fired = Arc::clone(&leaf_fired);
                    move || leaf_fired.store(true, Ordering::SeqCst)
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:448", __u48_sink)
            }],
        );
        // Single row: index 0 is the submenu trigger.
        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the press
        // goes through a runtime holding the menu as a popup
        // (`MenuOnARuntime`), with the pointer moved onto the row first.
        let mut m = MenuOnARuntime::mount(
            3_3005,
            Menu::new(vec![MenuItem::submenu(sub)]),
            menu_on_a_runtime::Point::new(0.0, 0.0),
        );
        let at = m.row_center(0);
        let result = runtime_input::press(&mut m.rt, at).down;

        // Canonical contract: activating a submenu row is a menu-internal
        // gesture — it MUST be consumed by the menu (open the child popup),
        // never fall through as Ignored to a background widget. A working
        // cascade would return Handled here.
        assert_eq!(
            result,
            EventResult::Handled,
            "ARCH §3.8 — clicking a MenuItem::Submenu row must be CONSUMED by \
             the menu (open the child cascade), never fall through as Ignored \
             to a background widget. AP#18: revert Menu::handle's Submenu \
             MouseDown arm (menu_widget.rs) → the row is Ignored again → RED."
        );
    });
}

/// GREEN — IN-MENU ACCELERATOR-KEY ROUTING (formerly INTENTIONAL RED).
///
/// A `ContextMenuEntry` / `MenuItem::Action` carries an
/// `accelerator: Option<Shortcut>` (e.g. ⌘C for Copy) that `Menu` PAINTS
/// (right-aligned shortcut column, menu_widget.rs). `Menu::handle`'s
/// KeyDown accelerator arm (`Menu::try_accelerator`) now MATCHES a
/// cmd/ctrl-modified chord against each ENABLED row's accelerator and, on
/// a hit, fires that row through the same channel precedence the MouseDown
/// / Enter arms use (the entry `FnOnce` carrier first, then the zero-arg
/// typed activation; a `Command` row fires `run_action`) and CONSUMES the key.
/// `Predefined` roles are skipped so their ⌘C/⌘V keep flowing to the
/// focused editor — see `Menu::try_accelerator` (mirrors the runtime-level
/// `Runtime::try_menu_accelerator`).
///
/// This test builds the [Cut, Copy] menu (both carry ⌘X / ⌘C), presses
/// ⌘C through the menu body, and asserts the Copy entry's FnOnce ran AND
/// the KeyDown was `Handled`. The contract-boundary edge cases (disabled
/// row no-op / non-matching chord Ignored / plain-key still Arrow-navs /
/// carrier FnOnce path) live in the four edge-case arms below.
///
/// AP#18 revert-replay: stash `Menu::handle`'s `try_accelerator` KeyDown
/// arm (menu_widget.rs) → `copy_ran` stays false → RED. Test name keeps
/// its historical `red_` prefix for git-archaeology continuity.
#[test]
fn red_pressing_entry_accelerator_fires_action() {
    on_main(|| {
        // p5i18n-15: the `entries[1].label.peek() == \"Copy"` fixture precondition
        // below resolves through `tr!`; install the en-US translator on this
        // worker thread so the precondition resolves to "Copy" (not the bare
        // `context-menu-copy` key) before we press its ⌘C accelerator.
        install_en_us_widgets_translator();
        let (body, activated) = live_context_menu::default_edit_rows();
        let entries = body.items();
        // Sanity: the Copy entry carries the ⌘C accelerator we will press.
        assert_eq!(live_context_menu::labels(&body)[1], "Copy");
        assert_eq!(
            live_context_menu::shortcut(&entries[1]),
            Some(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("C".to_owned())
            )),
            "fixture precondition: Copy's accelerator is ⌘C"
        );

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });
        let body = &body;
        let geo = openapp_signals::Signal::new(Some(openapp_geo::space::Rect::new(
            0.0, 0.0, 400.0, 4096.0,
        )));
        body.bind_committed_bounds_for_test(&geo);

        // Press ⌘C while the menu is open.
        let cmd_c = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("C".to_owned()),
            modifiers: primary(),
            repeat: false,
        }
        .build();
        let result = with_event_ctx(|ecx| body.handle(ecx, &cmd_c));

        // Canonical contract: an open menu routes a keypress matching a
        // row's accelerator to that row's action.
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.copy")],
            "ARCH §3.8 / A6-15: the select (click / Enter / accelerator) must fire the \
             row's ActionId through the ONE `activated()` event (rows are data; \
             `lower_entry` wires typed activation to the sink). AP#18: revert the arm → \
             nothing fires → RED."
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "a routed accelerator keypress must be consumed by the open menu"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  IN-MENU ACCELERATOR ROUTING — edge-case coverage (band-aid-immune)
//
//  These pin the exact contract boundaries of the KeyDown accelerator arm
//  in `Menu::handle` / `Menu::try_accelerator` so a future band-aid that
//  "greens" the happy path by over-firing (a disabled row, a non-matching
//  chord, or a plain unmodified key) is caught RED.
// ═══════════════════════════════════════════════════════════════════════

/// EDGE (a) — a DISABLED row's accelerator NO-OPS and is NOT `Handled`.
/// The chord matches the row's shortcut, but the `is_enabled()` gate in
/// `try_accelerator` rejects it, so the FnOnce never runs AND the event
/// falls through (`Ignored`) — a background editor must still see ⌘C.
#[test]
fn disabled_row_accelerator_no_ops_and_is_ignored() {
    on_main(|| {
        let fired = Arc::new(AtomicBool::new(false));
        // A single disabled Action row carrying the ⌘C accelerator.
        let items = vec![MenuItem::item(
            "Copy",
            Some(Shortcut::new(
                Modifiers::CMD,
                Key::Character("C".to_owned()),
            )),
            "u48.literal.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:627",
            {
                let __u48_callback = {
                    let fired = Arc::clone(&fired);
                    std::rc::Rc::new(move || fired.store(true, Ordering::SeqCst))
                };
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            },
        )
        .enabled(false)];
        let mut menu = Menu::new(items);
        let _geo = common::prepare_widget_geometry(
            &mut menu,
            openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 4096.0),
        );

        let result = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = "C";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_owned()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            })
        });

        assert!(
            !fired.load(Ordering::SeqCst),
            "a DISABLED row's accelerator must NOT fire its action even when \
             the chord matches (is_enabled gate)"
        );
        assert_eq!(
            result,
            EventResult::Ignored,
            "a disabled-row accelerator is NOT Handled — the chord falls \
             through so a focused background editor still sees it"
        );
    });
}

/// EDGE (b) — a NON-MATCHING modified chord is `Ignored` (falls through).
/// The menu carries a ⌘C row; pressing ⌘X (no such row) must not fire
/// anything and must not be claimed by the menu.
#[test]
fn non_matching_modified_chord_is_ignored() {
    on_main(|| {
        let fired = Arc::new(AtomicBool::new(false));
        let items = vec![{
            let __u48_label = "Copy";
            let __u48_shortcut = Some(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("C".to_owned()),
            ));
            let __u48_callback = {
                let fired = Arc::clone(&fired);
                move || fired.store(true, Ordering::SeqCst)
            };
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:626", __u48_sink)
        }];
        let mut menu = Menu::new(items);
        let _geo = common::prepare_widget_geometry(
            &mut menu,
            openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 4096.0),
        );

        // ⌘X — no row carries it.
        let result = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = "X";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_owned()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            })
        });

        assert!(
            !fired.load(Ordering::SeqCst),
            "a non-matching chord (⌘X vs the menu's ⌘C row) must fire nothing"
        );
        assert_eq!(
            result,
            EventResult::Ignored,
            "a non-matching modified chord falls through the accelerator arm \
             (Ignored) so it can reach a background consumer"
        );
    });
}

/// EDGE (c) — an UNMODIFIED plain key still routes to the Arrow/Enter
/// model unchanged. The accelerator arm's `cmd || ctrl` gate rejects a
/// bare keypress, so ArrowDown must still drive the `highlighted` model
/// exactly as before this feature. (A band-aid that matched chords
/// without the modifier gate would break bare-key nav.)
#[test]
fn unmodified_plain_key_routes_to_arrow_model() {
    on_main(|| {
        // Two enabled rows so ArrowDown has a selectable target.
        let items = vec![
            MenuItem::item("First", None, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:672", openapp_signals::Event::new()),
            MenuItem::item("Second", None, "u48.fixture.crates.openapp-widgets.tests.misc_3.arch_s3_8_context_menu_surface.rs:673", openapp_signals::Event::new()),
        ];
        let mut menu = Menu::new(items);
        let _geo = common::prepare_widget_geometry(
            &mut menu,
            openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 4096.0),
        );

        assert_eq!(menu.highlighted_for_test(), None, "no highlight initially");

        // A bare ArrowDown (no cmd/ctrl) must still drive the nav model.
        let r = with_event_ctx(|ecx| {
            menu.handle(ecx, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "ArrowDown is still consumed by the menu's keyboard nav model"
        );
        assert_eq!(
            menu.highlighted_for_test(),
            Some(0),
            "ArrowDown still highlights the first selectable row — the \
             accelerator arm's cmd/ctrl gate leaves plain-key nav untouched"
        );
    });
}

/// EDGE (d) — the entry_actions FnOnce (CARRIER) path fires on an
/// accelerator, not just typed activation. Builds a `ContextMenuWidget` from
/// `DefaultTextContextMenu` entries (the carrier channel), presses the
/// Copy row's ⌘C accelerator, and asserts the entry's
/// `FnOnce(&mut EventCtx)` — the §3.8/INV3 sink — ran (the no-op
/// typed activation sink on a carrier row could not flip this flag).
#[test]
fn accelerator_fires_lowered_row_id() {
    on_main(|| {
        install_en_us_widgets_translator();
        let (body, activated) = live_context_menu::default_edit_rows();
        let entries = body.items();
        assert_eq!(live_context_menu::labels(&body)[1], "Copy");
        assert_eq!(
            live_context_menu::shortcut(&entries[1]),
            Some(Shortcut::new(
                Modifiers::ACCELERATOR,
                Key::Character("C".to_owned())
            )),
            "fixture: Copy's accelerator is ⌘C"
        );

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });
        let body = &body;
        let geo = openapp_signals::Signal::new(Some(openapp_geo::space::Rect::new(
            0.0, 0.0, 400.0, 4096.0,
        )));
        body.bind_committed_bounds_for_test(&geo);

        let result = with_event_ctx(|ecx| {
            body.handle(ecx, &{
                let __w606_input_0 = "C";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_owned()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            })
        });

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.copy")],
            "ARCH §3.8 / A6-15: the select (click / Enter / accelerator) must fire the \
             row's ActionId through the ONE `activated()` event (rows are data; \
             `lower_entry` wires typed activation to the sink). AP#18: revert the arm → \
             nothing fires → RED."
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "a routed carrier-path accelerator is consumed by the open menu"
        );
    });
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
