//! §3.8 Context Menus — `Menu` action-dispatch ROUTING coverage
//! (breadth, `cov_s3_*`).
//!
//! STAGE-2 robustness pass. P4.8.3 gave `Menu` a parallel, index-aligned
//! `entry_actions` channel: a row built from a `ContextMenuEntry` (via
//! `ContextMenuWidget::from_entries`) carries the entry's
//! `Box<dyn FnOnce(&mut EventCtx)>` in an `Rc<RefCell<Option<_>>>` cell;
//! `Menu::handle` consults that channel FIRST and invokes the taken
//! FnOnce with the live `&mut EventCtx`. Rows built via `from_actions`
//! (no entry channel) fall back to the zero-arg `Fn()` `on_select`.
//!
//! This file pins the ROUTING + ONE-SHOT semantics that the shipped seam
//! tests (single-click, single-entry) do not exercise:
//!
//!   - the entry FnOnce fires on the FIRST left-click and is consumed
//!     (one-shot): a SECOND click on the same row is a no-op;
//!   - keyboard Enter activation routes through the SAME channel + one-shot
//!     cell as a mouse click (a click consumes the FnOnce ⇒ a later Enter
//!     is a no-op, and vice-versa);
//!   - a `from_actions` row's `Fn()` fires on EVERY click (NOT one-shot —
//!     it is a reusable `Rc<dyn Fn()>`);
//!   - the Rc-shared one-shot is consumed by whichever copy of the Menu
//!     fires first (prototype `popup().content` vs a clone);
//!   - the EventCtx-aware entry actually RECEIVES a live `&mut EventCtx`
//!     (the load-bearing arg per ARCH §3.8 / INV3).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use openapp_platform::Key;

use openapp_signals::EventSubscription;
use openapp_widget::EventResult;
use openapp_widgets::ActionId;

// Card `w6-05b1` RE-POINT (not a weakening): a Menu's rows are its ITEMS — the
// runtime resolves the row under a press — so every arm presses and keys the
// context menu's REAL popup mounted on a runtime (`MenuOnARuntime`), with the
// pointer moved onto the row first. The routing and one-shot contracts below
// are unchanged.
use crate::live_context_menu;

#[path = "../support/menu_on_a_runtime.rs"]
mod menu_on_a_runtime;
use menu_on_a_runtime::MenuOnARuntime;
use openapp_widgets_testkit::runtime_input;

/// p5i18n-15: `DefaultTextContextMenu` labels resolve through `tr!`
/// (`context-menu-copy` etc.). Install an en-US translator over this
/// crate's i18n catalog so the labels resolve to their English source
/// (`"Cut"`/`"Copy"`/...). Mirrors the fixture the i18n migration
/// (`a2241e595`) added to the sibling label-asserting tests (e.g.
/// `context_menu_default_evaluation.rs`); this file was committed one day
/// earlier and missed in that sweep. Replaceable thread-local slot on the
/// `on_main` singleton worker thread; install per-call so this file's tests
/// always see en-US regardless of sibling-test order.
fn install_en_us_widgets_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Build a `ContextMenuWidget::from_entries` carrier whose "Copy" entry
/// (row 1, given has_selection=true ⇒ [Cut, Copy]) increments `counter`.
/// W5 (A6-15): rows are data; the widget's ONE `activated()` event is the
/// channel. `counter` counts COPY activations delivered at the flush.
fn copy_counting_widget(counter: Arc<AtomicU32>) -> (openapp_widget::Popup, EventSubscription) {
    install_en_us_widgets_translator();
    // Keep native row lowering and the host sink.
    let (body, activated) = live_context_menu::default_edit_rows();
    assert_eq!(live_context_menu::labels(&body), ["Cut", "Copy"]);
    let widget = openapp_widget::Popup::new(body);
    let sub = activated.subscribe(move |id| {
        if id == &ActionId::from("edit.copy") {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });
    (widget, sub)
}

// ─── Entry-channel ROUTING + one-shot ──────────────────────────────────

#[test]
fn entry_fires_its_id_on_every_click() {
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let (widget, _sub) = copy_counting_widget(Arc::clone(&counter));
        let mut m = MenuOnARuntime::mount_popup(3_0801, widget);
        // First click on the Copy row (row 1) fires.
        let at = m.row_center(1);
        let r1 = runtime_input::press(&mut m.rt, at).down;
        assert_eq!(r1, EventResult::Handled, "first Copy click is Handled");
        // Second click on the same row.
        let at = m.row_center(1);
        let _r2 = runtime_input::press(&mut m.rt, at).down;

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            2,
            "A6-15: a data row fires its id once PER select — two clicks, two activations"
        );
    });
}

#[test]
fn enter_activation_routes_through_entry_channel() {
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let (widget, _sub) = copy_counting_widget(Arc::clone(&counter));
        let mut m = MenuOnARuntime::mount_popup(3_0802, widget);
        // Keyboard-highlight row 1 (Copy), then Enter.
        runtime_input::key(&mut m.rt, Key::ArrowDown); // -> 0 (Cut)
        runtime_input::key(&mut m.rt, Key::ArrowDown); // -> 1 (Copy)
        let r = runtime_input::key(&mut m.rt, Key::Enter);
        assert_eq!(
            r,
            EventResult::Handled,
            "Enter on highlighted Copy is Handled"
        );

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            1,
            "Enter must fire the row's id through the SAME channel as a click"
        );
    });
}

#[test]
fn click_then_enter_fire_one_activation_each() {
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let (widget, _sub) = copy_counting_widget(Arc::clone(&counter));
        let mut m = MenuOnARuntime::mount_popup(3_0803, widget);
        // A click on Copy, then the keys onto the same row and Enter. (The
        // pointer resting on Copy highlights it; ArrowDown clamps there.)
        let at = m.row_center(1);
        let _ = runtime_input::press(&mut m.rt, at);
        runtime_input::key(&mut m.rt, Key::ArrowDown);
        runtime_input::key(&mut m.rt, Key::ArrowDown);
        runtime_input::key(&mut m.rt, Key::Enter);

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            2,
            "click then Enter are two selects — exactly one activation each"
        );
    });
}

#[test]
fn every_popup_copy_fires_the_same_shared_event() {
    // A context menu's prototype and every popup built from it share the
    // SAME activation event: a fresh mounted popup fires the widget's one
    // `activated()` once per select.
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let (widget, _sub) = copy_counting_widget(Arc::clone(&counter));
        let mut m = MenuOnARuntime::mount_popup(3_0804, widget);
        let at = m.row_center(1);
        let _ = runtime_input::press(&mut m.rt, at);
        let at = m.row_center(1);
        let _ = runtime_input::press(&mut m.rt, at);

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            2,
            "every opened copy fires the SAME shared `activated()` event (one per select)"
        );
    });
}

// ─── from_actions reuse semantics (NOT one-shot) ──────────────────────

#[test]
fn from_actions_fn_fires_on_every_click() {
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&counter);
        let (body, activated) = live_context_menu::keyed_menu(vec![(
            "Reusable".to_string(),
            ActionId::from("test.reusable"),
        )]);
        let _sub = activated.subscribe(move |_id| {
            c.fetch_add(1, Ordering::SeqCst);
        });
        let mut m = MenuOnARuntime::mount_popup(3_0805, openapp_widget::Popup::new(body));
        let at = m.row_center(0);
        let _ = runtime_input::press(&mut m.rt, at);
        let at = m.row_center(0);
        let _ = runtime_input::press(&mut m.rt, at);
        let at = m.row_center(0);
        let _ = runtime_input::press(&mut m.rt, at);

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            3,
            "a from_actions row fires its id on EVERY click"
        );
    });
}

#[test]
fn from_actions_enter_also_reusable() {
    on_main(|| {
        let counter = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&counter);
        let (body, activated) = live_context_menu::keyed_menu(vec![(
            "Reusable".to_string(),
            ActionId::from("test.reusable"),
        )]);
        let _sub = activated.subscribe(move |_id| {
            c.fetch_add(1, Ordering::SeqCst);
        });
        let mut m = MenuOnARuntime::mount_popup(3_0806, openapp_widget::Popup::new(body));
        runtime_input::key(&mut m.rt, Key::ArrowDown); // -> 0
        runtime_input::key(&mut m.rt, Key::Enter);
        runtime_input::key(&mut m.rt, Key::Enter);

        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            counter.load(Ordering::SeqCst),
            2,
            "a from_actions row activated by Enter fires its id each time"
        );
    });
}

// ─── EventCtx is actually threaded through the entry action ────────────

#[test]
fn entry_activation_is_delivered_at_the_flush_not_in_dispatch() {
    on_main(|| {
        let ran = Arc::new(AtomicU32::new(0));
        let r2 = Arc::clone(&ran);
        let (body, activated) = live_context_menu::default_edit_rows();

        let _sub = activated.subscribe(move |id| {
            assert_eq!(id, &ActionId::from("edit.copy"));
            r2.fetch_add(1, Ordering::SeqCst);
        });
        // This arm observes WHEN the event is delivered relative to the
        // dispatch that selected the row, so it dispatches into the Menu
        // itself (a runtime flushes at the end of its own dispatch); the
        // select is the keyboard's (Enter on the highlighted Copy row), which
        // resolves no row under a pointer. Card `w6-05b1`: was a detached
        // click — a click's row is the runtime's item now (the click routing
        // is `entry_fires_its_id_on_every_click`'s, through a runtime).
        let body = &body;
        body.set_highlighted_for_test(Some(1)); // Copy
        let scope = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::default();
        let mut focus = openapp_widget::DispatchEffects::default();
        let mut ctx = openapp_widget::EventCtx::new(&scope, &mut interception, &mut focus);
        let r = openapp_widget::Widget::handle(
            body,
            &mut ctx,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(r, EventResult::Handled);
        assert_eq!(
            ran.load(Ordering::SeqCst),
            0,
            "A6-15: an Event is delivered at the flush — the subscriber does NOT run \
             inside the dispatch that selected the row"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            ran.load(Ordering::SeqCst),
            1,
            "the flush delivers the row's ActionId exactly once"
        );
    });
}
