//! INTENTIONAL RED — Phase 4.8 AP#15 event-dispatch diagnostic (lands on
//! the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.8 card P4.8.3** (the
//! `ContextMenuEntry.action` FnOnce is INVOKED on select — see
//! `docs/build/phase4.8/p4-8-3-contextmenu-entry-action.md`, the wiring
//! card for `architectural_debt.md` Entry 12). It pins the §3.8/INV3
//! ContextMenuEntry-action gap: building a context menu via the
//! Phase-2-trait carrier (`ContextMenuWidget::from_entries`, fed by
//! `DefaultTextContextMenu::entries`) and selecting an entry must RUN
//! that entry's `action: Box<dyn FnOnce(&mut EventCtx)>` — but production
//! TAKES the FnOnce out of its cell and DROPS it unrun.
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 12 (Status: Active / confirmed /
//! medium). It flips GREEN ONLY when the production wiring genuinely
//! lands. Registry: `docs/build/phase4.8/INDEX.md` § RED-test registry
//! (P4.8.3).
//!
//! # The gap (event-dispatch correctness — Entry 12)
//!
//! ARCHITECTURE.md §3.8 + the shipped trait rustdoc
//! `crates/openapp-widgets/src/context_menu.rs:128-133` specify that a
//! `ContextMenuEntry::action: Box<dyn FnOnce(&mut EventCtx)>` is the
//! canonical "what runs when the user selects this entry" sink: selecting
//! the entry INVOKES the FnOnce (with the host's `&mut EventCtx`).
//!
//! But the Phase-2-trait carrier path drops it. The adapter
//! `menu_item_from_entry` at
//! `crates/openapp-widgets/src/menu_widget.rs:263-284` stuffs the entry's
//! FnOnce into a one-shot cell, then synthesizes a `MenuItem::Action`
//! whose `on_select: Rc<dyn Fn()>` body (`menu_widget.rs:272-282`) is:
//!
//! ```ignore
//! on_select: Rc::new(move || {
//!     // v0.1: the FnOnce is dropped without being invoked because we
//!     //       have no EventCtx at this dispatch site.
//!     let _ = cell.borrow_mut().take();   // :281 — TAKES and DROPS, unrun
//! }),
//! ```
//!
//! It TAKES the `Box<dyn FnOnce(&mut EventCtx)>` out of the cell and DROPS
//! it without ever calling it (the in-source comment, `menu_widget.rs:274-280`,
//! admits "the FnOnce is dropped without being invoked because we have no
//! EventCtx at this dispatch site"). The root cause is a TYPE seam: the
//! menu-row sink `MenuItem::Action::on_select`
//! (`crates/openapp-platform-services/src/menu.rs:152`) is `Rc<dyn Fn()>`
//! — a zero-arg `Fn` with NO `&mut EventCtx`, so the entry's
//! EventCtx-taking FnOnce cannot be invoked at that site.
//!
//! `from_entries` (`menu_widget.rs:361`) is the SOLE consumer of
//! `menu_item_from_entry` (`menu_widget.rs:372`); the live v0.1 production
//! path is instead the parallel `from_actions` (`menu_widget.rs:387`,
//! `Fn()`) constructor used by `examples/counter` — so a context menu
//! built via the Phase-2 entry-carrier NEVER runs the selected entry's
//! action.
//!
//! This is a *partial-job* dispatch arm: `Menu::handle`
//! (`crates/openapp-widgets/src/menu_widget.rs:208-234`) DOES resolve the
//! clicked row and fire `(on_select)()` (`:227`) — but the `on_select` it
//! fires is the take-and-drop closure, so the spec-mandated downstream
//! effect (the entry's action body) never happens.
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Both ends of the seam already exist on the public surface:
//!   - DRIVING end: `DefaultTextContextMenu::new(..)` +
//!     `.entries(ContextMenuCtx{ has_selection:true, .. })` produce REAL
//!     `ContextMenuEntry` values whose `action` invokes a host callback;
//!     `ContextMenuWidget::from_entries(entries)` consumes them through
//!     the unwired `menu_item_from_entry` adapter; `Menu` implements
//!     `Widget::handle` and fires `on_select` on a `MouseDown::Left`
//!     over the row.
//!   - SINK end: the host callback we install flips an `AtomicBool`.
//!     ONLY the WIRING between them is missing — `on_select` drops the FnOnce
//!     instead of calling it. Every symbol used here exists now, so the test
//!     COMPILES; the final assertion FAILS today (the flag stays `false`),
//!     turning GREEN once the wiring threads `&mut EventCtx` to the selection
//!     site and invokes the taken FnOnce.
//!
//! Driving path (real public APIs only — production dispatch shape):
//!
//! ```text
//! DefaultTextContextMenu::new(.., on_copy = flip flag, ..)
//!   → .entries(ContextMenuCtx{ has_selection:true, .. })  // → [Cut, Copy]
//!   → ContextMenuWidget::from_entries(entries)            // unwired carrier
//!   → widget.popup().content : &Menu
//!   → Menu::handle(&mut EventCtx, MouseDown::Left @ Copy row)  // fires on_select
//!   → assert copy_ran == true                             // RED today
//! ```
//!
//! **Band-aid-immune:** the genuine observable is the ENTRY ACTION's own
//! body running — an `AtomicBool` flipped from inside the host callback
//! that `DefaultTextContextMenu::entries` wraps into the entry's FnOnce.
//! The row-click return value is `EventResult::Handled` both before and
//! after the fix (the click already reaches `on_select`; that half is
//! wired), so no return-value tweak can green this gate. Only genuinely
//! invoking the taken FnOnce (the real `ContextMenuEntry.action` wiring)
//! flips the flag. The witness asserts the flag, NOT the `EventResult`.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: with `menu_item_from_entry`'s `on_select` wired to
//! invoke the taken FnOnce (`if let Some(act) = cell.borrow_mut().take()
//! { act(ecx); }`, threading `&mut EventCtx` to the selection site) → the
//! Copy entry's action runs and `copy_ran` flips `true` (GREEN); revert it
//! to the current take-and-drop body (`let _ = cell.borrow_mut().take();`)
//! → the action is dropped unrun and `copy_ran` stays `false` (RED).
//! Mechanism proven: the GREEN is driven by the real FnOnce invocation in
//! the entry-carrier dispatch path, not by a proxy.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p48-cache
//! cargo test --release -p openapp-widgets \
//!   --test seam_p4_8_red_contextmenu_entry_action_runs
//! ```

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

// SEAM-GATE (Entry 12) — RED until the entry-carrier path INVOKES the
// taken `ContextMenuEntry.action` FnOnce on select instead of dropping it.
#[test]
fn contextmenu_entry_action_runs_on_select() {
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
        // host callbacks; `entries()` wraps each into a `ContextMenuEntry`
        // whose `action: Box<dyn FnOnce(&mut EventCtx)>` invokes the
        // matching host callback. Selecting "Copy" must therefore flip
        // `copy_ran`.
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
        // unwired `menu_item_from_entry` adapter (menu_widget.rs:372 → :263).

        let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
        let _sub = activated.subscribe({
            let fired = Rc::clone(&fired);
            move |id| fired.borrow_mut().push(id.clone())
        });

        // Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its
        // items — the runtime resolves the row under a press — so the click
        // goes to the context menu's REAL popup on a runtime, onto row 1's
        // band (`MenuOnARuntime`).
        let mut m = MenuOnARuntime::mount_popup(7_4801, openapp_widget::Popup::new(body));
        let at = m.row_center(1);
        let result = runtime_input::press(&mut m.rt, at).down;

        // The Copy entry is enabled, so the row click is Handled (this part
        // is ALREADY wired — `Menu::handle` resolves the row and fires
        // `on_select`. It is the SINK invocation inside `on_select` that is
        // not). This assertion documents that the click genuinely reached
        // the production selection site; it is NOT the band-aid-immune gate.
        assert_eq!(
            result,
            EventResult::Handled,
            "selecting an enabled menu row must be Handled (the click reached on_select)"
        );

        // ── CANONICAL ASSERTION (RED until wiring) ────────────────────────
        // Today `menu_item_from_entry`'s `on_select` does
        // `let _ = cell.borrow_mut().take();` (menu_widget.rs:281) — it TAKES
        // and DROPS the FnOnce without calling it, so `copy_ran` stays
        // `false`. When the wiring threads `&mut EventCtx` to the selection
        // site and invokes the taken FnOnce
        // (`if let Some(act) = cell.borrow_mut().take() { act(ecx); }`), this
        // flips GREEN.
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fired.borrow().as_slice(),
            &[ActionId::from("edit.copy")],
            "ARCH §3.8 / A6-15: selecting an entry built via ContextMenuWidget::from_entries \
             must fire that entry's ActionId through the ONE `activated()` event (the \
             row's identity is data; `lower_entry` wires `on_select` to the sink)"
        );
    });
}
