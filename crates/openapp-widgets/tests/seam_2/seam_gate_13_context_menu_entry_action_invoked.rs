// SEAM-GATE #13: ContextMenuEntry.action FnOnce dropped unrun in menu_item_from_entry —
// ARCH §3.8 ContextMenuEntry (INV3): FnOnce invoked on select — RED until migration (architectural_debt.md).
//
//! # What this gate pins
//!
//! The architecture (`crates/openapp-widgets/src/context_menu.rs:128-133`,
//! ARCH §3.8) specifies that a [`ContextMenuEntry`]'s `action:
//! Box<dyn FnOnce(&mut EventCtx)>` is the canonical "what runs when the
//! user selects this entry" sink: selecting the entry INVOKES the FnOnce
//! (with the host's `&mut EventCtx`).
//!
//! Production ships the legacy/no-op on the `from_entries` carrier path.
//! `menu_widget.rs::menu_item_from_entry` (HEAD lines 263-284) stuffs the
//! entry's `FnOnce` into an `Rc<RefCell<Option<Box<…>>>>` cell, then the
//! `MenuItem::activate` `Fn()` it synthesizes does
//!
//! ```ignore
//! on_select: Rc::new(move || { let _ = cell.borrow_mut().take(); })
//! ```
//!
//! — it TAKES the FnOnce out of the cell and DROPS it without ever
//! calling it (the in-source comment admits "the FnOnce is dropped
//! without being invoked because we have no EventCtx at this dispatch
//! site"). The canonical wiring (thread `&mut EventCtx` to typed activation
//! and `act(ecx)` the taken FnOnce) is unwired; the live v0.1 path is
//! the parallel `from_actions` (`Fn()`) constructor instead.
//!
//! # Why this COMPILES today and FAILS today
//!
//! Both ends already exist:
//!   - DRIVING end: `DefaultTextContextMenu::entries(...)` is a real
//!     public API that produces real `ContextMenuEntry` values whose
//!     `action` invokes a host callback; `ContextMenuWidget::from_entries`
//!     consumes them and routes them through the unwired
//!     `menu_item_from_entry`; `Menu` implements `Widget::handle`
//!     and fires typed activation on a `MouseDown::Left` over the row.
//!   - SINK end: the host callback we install (flips an `AtomicBool`).
//!     Only the WIRING between them is missing — the typed activation drops the
//!     FnOnce instead of calling it. So the test compiles (every symbol is
//!     present) and the final assertion FAILS today (the flag stays `false`),
//!     turning GREEN once the migration invokes the taken FnOnce on select.
//!
//! # Driving path (real public APIs only)
//!
//!   DefaultTextContextMenu::new(.., on_copy = flip flag, ..)
//!     → .entries(ContextMenuCtx{has_selection:true, ..})  // → [Cut, Copy]
//!     → ContextMenuWidget::from_entries(entries)           // unwired carrier
//!     → widget.popup().content : &Menu
//!     → Menu::handle(MouseDown::Left @ Copy row)           // fires on_select
//!     → assert flag == true                                // RED today

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_widget::EventResult;
use openapp_widgets::ActionId;

use std::cell::RefCell;
use std::rc::Rc;

use crate::live_context_menu;
#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;
use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

// Card `w6-05b1`: was `const ROW_HEIGHT: f32 = 24.0` — the assumed pitch of a
// detached `Menu::handle` press; the press goes through a runtime now.

// SEAM-GATE #13 — RED until migration wires ContextMenuEntry.action through on_select.
#[test]
fn context_menu_entry_action_fnonce_runs_on_select() {
    on_main(|| {
        // p5i18n-15: the DefaultTextContextMenu labels now resolve through
        // `tr!`; install an en-US translator over this crate's i18n catalog so the
        // "Copy" fixture-precondition label resolves to its English source string.
        let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
        openapp_i18n::install_translator(std::rc::Rc::new(
            openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
                .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
        ));

        // ── SINK: a Send-safe flag the entry's action flips. ──────────────
        // `DefaultTextContextMenu::new` takes `Fn(&mut EventCtx) + 'static`
        // host callbacks; the produced `ContextMenuEntry::action` is a
        // `FnOnce(&mut EventCtx)` that invokes the matching host callback.
        // Selecting "Copy" must therefore flip `copy_ran`.
        // W5 (A6-15): `DefaultTextContextMenu::new()` takes no callbacks — each
        // row carries its `ActionId`; the surface's ONE `activated()` event is
        // the channel a select reports through.
        let (body, activated) = live_context_menu::default_edit_rows();
        let entries = body.items();
        assert_eq!(
            entries.len(),
            2,
            "fixture precondition: has_selection ⇒ [Cut, Copy]; got {} entries",
            entries.len()
        );
        assert_eq!(
            live_context_menu::labels(&body)[1],
            "Copy",
            "fixture precondition: row 1 is the Copy entry whose action flips the flag"
        );

        // Carrier under test: `from_entries` routes each entry through the
        // unwired `menu_item_from_entry` adapter.

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });

        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the click
        // goes to the context menu's REAL popup on a runtime, onto row 1's
        // band (`MenuOnARuntime`).
        let mut m = MenuOnARuntime::mount_popup(2_1301, openapp_widget::Popup::new(body));
        let at = m.row_center(1);
        let result = runtime_input::press(&mut m.rt, at).down;

        // The Copy entry is enabled, so the row click is Handled (this part
        // is already wired — it is the SINK invocation that is not).
        assert_eq!(
            result,
            EventResult::Handled,
            "selecting an enabled menu row must be Handled (the click reached on_select)"
        );

        // ── CANONICAL ASSERTION (RED until migration) ─────────────────────
        // Today `menu_item_from_entry`'s on_select does
        // `let _ = cell.borrow_mut().take();` — it TAKES and DROPS the
        // FnOnce without calling it, so `copy_ran` is still false. When the
        // migration threads `&mut EventCtx` into on_select and invokes the
        // taken FnOnce (`if let Some(act)=cell.take(){act(ecx);}`), this
        // flips GREEN.
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.copy")],
            "ARCH §3.8 / A6-15: selecting an entry built via ContextMenuWidget::from_entries \
             must fire that entry's ActionId through the ONE `activated()` event (the \
             row's identity is data; `lower_entry` wires typed activation to the sink)"
        );
    });
}
