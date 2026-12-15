//! **Card T1 — A1-16: `menu_focused_window` must be reset when that window
//! closes.**
//!
//! The `WidgetApp` tracks which window last gained focus in
//! `menu_focused_window` (set on `FocusGained`), and `about_to_wait` routes
//! every drained predefined edit-role selection (`Cut`/`Copy`/`Paste`/…) to
//! THAT window's runtime by synthesizing the role's canonical keystroke. The
//! id was set on `FocusGained` but never reset on close: a window that gained
//! menu focus and then closed left the id dangling at a removed runtime, so
//! `about_to_wait`'s `runtimes.get_mut(&menu_focused_window)` missed and every
//! edit-role menu action was silently dropped until the next `FocusGained`
//! re-pointed it.
//!
//! # Driven through the real machinery
//!
//! Two production windows, each rooted with a focused keystroke-recording
//! leaf. The role is queued through the SAME public producer every selection
//! path converges on (`openapp_platform_services::dispatch_menu_role` — native
//! target-action + in-canvas click both call it) and drained by the real
//! `App::about_to_wait` frame hook. The observable is WHICH window's focused
//! leaf received the synthesized `⌘C` — a positive, band-aid-immune signal
//! (not the routing-miss trace, so an AP#18 revert of the whole production hunk
//! still re-REDs).
//!
//! # Teeth
//!
//! Phase 1 (GREEN control): with window B focused and LIVE, the drained Copy
//! routes to B's leaf. Phase 2 (the fix): after `on_window_close(B)`, the
//! drained Copy must route to MAIN's leaf — the reset target — and the process
//! must survive. At HEAD-before-fix the id dangles at the removed B runtime and
//! MAIN's leaf never sees the keystroke.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, EventResult, Key, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_platform_services::{dispatch_menu_role, MenuRole};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

use crate::harness::{make_painter, on_main, VIEWPORT};

/// A focusable leaf that records every `KeyDown` key it receives.
struct KeyProbe {
    seen: Rc<RefCell<Vec<Key>>>,
}
impl Renderable for KeyProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for KeyProbe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { key, .. } = e {
            self.seen.borrow_mut().push(key.clone());
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// Focus `window`'s root leaf so a synthesized keystroke routed to it lands on
/// the `KeyProbe`.
fn focus_root(app: &mut WidgetApp, window: WindowId) {
    let root = app
        .runtime(window)
        .expect("runtime is live")
        .root()
        .expect("root is pinned");
    app.runtime_mut(window)
        .expect("runtime is live")
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(root));
}

#[test]
fn a1_16_menu_focus_resets_to_main_when_focused_window_closes() {
    on_main(|| {
        let seen_main: Rc<RefCell<Vec<Key>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_b: Rc<RefCell<Vec<Key>>> = Rc::new(RefCell::new(Vec::new()));

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _dispatcher = install_production_dispatcher_for_test_support();

        let main_probe = {
            let seen = Rc::clone(&seen_main);
            move || {
                WidgetApp::root(KeyProbe {
                    seen: Rc::clone(&seen),
                })
            }
        };
        let b_probe = {
            let seen = Rc::clone(&seen_b);
            move |_id: WindowId| -> Box<dyn Widget> {
                Box::new(KeyProbe {
                    seen: Rc::clone(&seen),
                })
            }
        };
        let mut app = WidgetApp::new(main_probe).with_per_window_body(b_probe);

        // Open window B through the production deferred-creation path.
        let handle_b = WindowHandle::open(WindowConfig::default().title("menu-b")).expect("open B");
        let pending = drain_deferred_queue_for_test_support();
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let a = WindowId::MAIN;
        let b = handle_b.id();
        assert_ne!(a, b, "[setup] A and B distinct");

        // Warmup paint so both roots mount, then focus each leaf.
        {
            let mut p = make_painter();
            app.draw(a, &mut p, VIEWPORT);
            app.draw(b, &mut p, VIEWPORT);
        }
        focus_root(&mut app, a);
        focus_root(&mut app, b);

        // B gains focus → menu_focused_window == B.
        let _ = app.on_event(b, &UiEvent::FocusGained);

        // ── PHASE 1 (GREEN control): the drained Copy routes to LIVE B. ──
        dispatch_menu_role(MenuRole::Copy);
        let _ = app.about_to_wait();
        assert_eq!(
            seen_b.borrow().len(),
            1,
            "control: with B focused and live, the drained Copy role must synthesize a \
             keystroke into B's focused leaf (proves the routing pipeline)"
        );
        assert!(
            seen_main.borrow().is_empty(),
            "control: MAIN's leaf must NOT receive B's routed keystroke"
        );
        seen_b.borrow_mut().clear();
        seen_main.borrow_mut().clear();

        // ── Close B. menu_focused_window still names B (the dangling id). ──
        let closed = app.on_window_close(b);
        assert!(closed, "default on_window_close returns true");

        // ── PHASE 2 (the fix): the next drained Copy must route to MAIN. ──
        dispatch_menu_role(MenuRole::Copy);
        // Must not panic on the dead-window lookup.
        let _ = app.about_to_wait();

        assert_eq!(
            seen_main.borrow().len(),
            1,
            "A1-16 BINDING: after on_window_close(B), menu_focused_window must reset to MAIN so \
             the drained Copy role routes to MAIN's live leaf. At HEAD-before-fix the id dangled \
             at the removed B runtime, about_to_wait's runtimes.get_mut(&menu_focused_window) \
             missed, and the edit-role action was silently dropped — MAIN's leaf saw nothing."
        );
        assert_eq!(
            seen_main.borrow()[0],
            Key::Character("c".to_string()),
            "the routed role synthesizes the canonical ⌘C chord"
        );
    });
}
