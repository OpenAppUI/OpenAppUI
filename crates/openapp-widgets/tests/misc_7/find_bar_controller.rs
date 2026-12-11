//! P1.8.5 — `FindBarController` programmatic API integration tests.
//!
//! Exercises the load-bearing equivalence claim (AC 8) — the Cmd+F
//! dispatcher arm and the `WindowHandle::find_bar().show()` controller
//! both route through `Runtime::surface_find_bar` /
//! `Runtime::dismiss_find_bar`. There is ONE code path that toggles
//! the FindBar; the controller and the keybinding both reach it.
//!
//! Per-window-isolation test (AC 9): each window has independent
//! FindBar overlay state; toggling window A's controller does not
//! affect window B's bar.

use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{FindBarController, Key, Modifiers, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a runtime with one TextField root.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 30.0,
    });
    runtime
}

/// AC 13 first integration test — the controller's `show()` followed
/// by Cmd+F drives the canonical toggle. Pre-P3.5.10 this test asserted
/// the "Cmd+F always re-surfaces a fresh bar" idempotent shape (the
/// bar stayed visible across both presses). Post-P3.5.10 the Cmd+F
/// intercept arm is toggle-aware (`if find_bar.is_some() {
/// dismiss_find_bar() } else { surface_find_bar() }`), so the
/// dispatcher's drain-then-intercept ordering produces:
///
/// 1. `drain_find_bar_commands` surfaces the bar via the controller's
///    `Show` command.
/// 2. The Cmd+F intercept arm reads `find_bar.is_some() == true` and
///    routes to `dismiss_find_bar`.
///
/// Net: after one dispatch the bar is dismissed. The load-bearing
/// equivalence claim (AC 8) is preserved — both code paths terminate
/// at the same internal toggle path (`surface_find_bar` /
/// `dismiss_find_bar`); the test now pins the post-P3.5.10 semantic.
#[test]
fn find_bar_controller_show_then_cmd_f_routes_through_toggle() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(101).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "hello world");

        // Mint a controller bound to this window's state via a
        // __test-support `WindowHandle`.
        let handle = empty_window_handle_for_test_support(id);
        let controller: FindBarController = handle.find_bar();

        // Programmatic show via the controller. Pushes Show onto the
        // queue + sets the visible signal eagerly.
        controller.show();
        assert!(
            controller.visible_signal().get(),
            "show() set is_visible.get() to true (write-now)"
        );

        // Drain the queue (Show -> surface_find_bar) + dispatch the
        // Cmd+F arm (post-P3.5.10: bar is now Some -> dismiss).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        // Post-P3.5.10 net effect: bar dismissed (toggle).
        assert!(
            runtime.find_bar_mut().is_none(),
            "post-P3.5.10: drain Show surfaces bar; Cmd+F intercept then sees is_some() and dismisses (toggle close)"
        );
        // dismiss_find_bar wrote the canonical visibility signal to
        // false; the controller observes the same signal.
        assert!(
            !controller.visible_signal().get(),
            "is_visible signal flips false after the toggle-close path runs"
        );
    });
}

/// AC 13 second integration test — per-window FindBar isolation.
/// Showing the bar in window A does not surface a bar in window B.
#[test]
fn find_bar_controller_per_window_isolation() {
    on_main(|| {
        let id_a = WindowId::from_raw(std::num::NonZeroU64::new(201).unwrap());
        let id_b = WindowId::from_raw(std::num::NonZeroU64::new(202).unwrap());
        let mut runtime_a = make_runtime_with_text_field(id_a, "A content");
        let mut runtime_b = make_runtime_with_text_field(id_b, "B content");

        let handle_a = empty_window_handle_for_test_support(id_a);
        let handle_b = empty_window_handle_for_test_support(id_b);
        let controller_a: FindBarController = handle_a.find_bar();
        let controller_b: FindBarController = handle_b.find_bar();

        // Show A only.
        controller_a.show();
        // Drain A's queue.
        let _ = runtime_a.dispatch_event(&UiEvent::FocusGained);
        // Drain B's queue (no commands queued there).
        let _ = runtime_b.dispatch_event(&UiEvent::FocusGained);

        // A's bar surfaced; B's did not.
        assert!(
            runtime_a.find_bar_mut().is_some(),
            "controller A's show() surfaced runtime A's bar"
        );
        assert!(
            runtime_b.find_bar_mut().is_none(),
            "controller A's show() did NOT affect runtime B"
        );

        // Signals reflect the same isolation.
        assert!(controller_a.visible_signal().get());
        assert!(!controller_b.visible_signal().get());
    });
}

/// Cmd+F (the keybinding path) DOES drive the controller's signal —
/// both paths converge at `surface_find_bar` which writes the signal.
/// Verifies AC 8's "single internal-toggle path" from the OTHER
/// direction (keybinding → signal observer).
#[test]
fn cmd_f_keybinding_updates_controller_visible_signal() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(301).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "x");
        let handle = empty_window_handle_for_test_support(id);
        let controller: FindBarController = handle.find_bar();

        // Pre-state: not visible.
        assert!(!controller.visible_signal().get());

        // Dispatch Cmd+F — drives `surface_find_bar` which sets the
        // signal as part of the same internal-toggle path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // Post-Cmd+F: bar is up AND signal reflects it.
        assert!(runtime.find_bar_mut().is_some());
        assert!(
            controller.visible_signal().get(),
            "Cmd+F → surface_find_bar wrote visible=true"
        );

        // Esc dismisses — also writes the signal.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert!(runtime.find_bar_mut().is_none());
        assert!(
            !controller.visible_signal().get(),
            "Esc → dismiss_find_bar wrote visible=false"
        );
    });
}
