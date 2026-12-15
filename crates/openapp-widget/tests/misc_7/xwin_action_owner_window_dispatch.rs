//! Cross-window isolation (P1 #1) — window-scoped action-registry
//! dispatch + close eviction.
//!
//! Pre-fix, the Tier-3c global-shortcut fallback scanned the whole
//! action registry with NO window filter: two windows binding the SAME
//! chord (the natural `with_per_window_body` + `shortcut_palette`
//! shape) both fired the first-by-id window's closure — one window's
//! palette toggled from the OTHER window, and its own was permanently
//! unreachable. And with no unbind-on-close, a closed window's binding
//! kept eating the chord (writing disposed signals) forever.
//!
//! This file pins the fix at the DISPATCHER + REGISTRY layer with raw
//! `ActionDef`s (the widget-level stamp seam is pinned by
//! `openapp-widgets/tests/xwin_shortcut_palette_owner.rs`):
//!
//! 1. same chord, two owner-scoped actions → each window fires ITS
//!    OWN action only;
//! 2. an UN-owned (app-global) action still fires from any window;
//! 3. window close evicts its owned actions (the platform close-
//!    observer fan-out), leaving global actions untouched.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::window::notify_window_close_observers_for_test_support;
use openapp_platform::{App, EventResult, Key, Modifiers, Shortcut, WindowConfig};
use openapp_platform_services::{
    register_action, registered_actions, set_action_owner_window, ActionDef, ActionId,
};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (signal thread-affinity) ──────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// Inert root — the chords under test route through the Tier-3c
/// pre-pass, never the focused chain.
struct InertRoot;
impl Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn shortcut(c: &str) -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character(c.to_string()))
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=xwin-owner-scoped-actions-fire-per-window-and-evict-on-close
#[test]
fn owner_scoped_actions_fire_per_window_and_evict_on_close() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };

        // Two windows: MAIN (eager) + a second app window.
        let mut app = WidgetApp::new(|| WidgetApp::root(InertRoot));
        let win_a = openapp_platform::WindowId::MAIN;
        let win_b = app.create_window(WindowConfig::default());
        assert_ne!(win_a, win_b);

        // Same chord (⌘9), one action per window — the two-palette
        // shape. `fired_a` sorts FIRST by id: pre-fix BOTH windows
        // fired it.
        let fired_a = Rc::new(Cell::new(0u32));
        let fired_b = Rc::new(Cell::new(0u32));
        let (fa, fb) = (Rc::clone(&fired_a), Rc::clone(&fired_b));
        register_action(
            ActionDef::new("xwin.a.palette", "A's palette")
                .shortcut(shortcut("9"))
                .owner_window(win_a),
        )
        .listen(move |_| fa.set(fa.get() + 1));
        register_action(
            ActionDef::new("xwin.b.palette", "B's palette")
                .shortcut(shortcut("9"))
                .owner_window(win_b),
        )
        .listen(move |_| fb.set(fb.get() + 1));
        // An app-GLOBAL action on a different chord (⌘8): no owner.
        let fired_global = Rc::new(Cell::new(0u32));
        let fg = Rc::clone(&fired_global);
        register_action(ActionDef::new("xwin.global", "Global").shortcut(shortcut("8")))
            .listen(move |_| fg.set(fg.get() + 1));

        // ⌘9 dispatched IN window B fires B's action ONLY.
        assert_eq!(
            app.on_event(win_b, &{
                let __w606_input_0 = "9";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::CMD,
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            (fired_a.get(), fired_b.get()),
            (0, 1),
            "a chord dispatched in window B must fire B's OWN binding — \
             pre-fix the first-by-id (A's) fired from every window"
        );

        // ⌘9 dispatched IN window A fires A's action ONLY.
        assert_eq!(
            app.on_event(win_a, &{
                let __w606_input_0 = "9";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::CMD,
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!((fired_a.get(), fired_b.get()), (1, 1));

        // The UN-owned action fires from BOTH windows.
        assert_eq!(
            app.on_event(win_a, &{
                let __w606_input_0 = "8";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::CMD,
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            app.on_event(win_b, &{
                let __w606_input_0 = "8";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::CMD,
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(fired_global.get(), 2, "app-global actions stay global");

        // Window A closes: its owned action is EVICTED; the global and
        // B's survive. (The registry subscribes to the close fan-out on
        // the first set_action_owner_window / eviction registration —
        // exercise that seam explicitly here.)
        set_action_owner_window(&ActionId::from("xwin.a.palette"), win_a);
        notify_window_close_observers_for_test_support(win_a);
        let ids: Vec<String> = registered_actions()
            .into_iter()
            .map(|a| a.id.as_str().to_owned())
            .collect();
        assert!(
            !ids.contains(&"xwin.a.palette".to_string()),
            "closing window A must evict A's owned binding — pre-fix the \
             stale closure ate the chord (writing disposed signals) forever"
        );
        assert!(ids.contains(&"xwin.b.palette".to_string()));
        assert!(ids.contains(&"xwin.global".to_string()));

        // Post-close, ⌘9 in B still fires B's binding.
        assert_eq!(
            app.on_event(win_b, &{
                let __w606_input_0 = "9";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::CMD,
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(fired_b.get(), 2);

        drop(app);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}
