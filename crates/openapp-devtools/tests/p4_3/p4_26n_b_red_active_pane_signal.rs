//! dr-02 — Active-pane reactive signal + Cmd+N cycling.
//!
//! Provenance: originally the three RED witnesses of
//! `docs/build/phase4/p4-26n-b-cross-cuts-and-accuracy.md` § Sub-G
//! (red_until_carrier=P4.27b): a DevTools "active-pane" reactive signal that
//! changes on Cmd+N and on a Tab-header click, and persists across window
//! close/reopen. Each demanded an `active_pane::changed` TRACE EVENT with a
//! `pane_index` field.
//!
//! Carrier reality: the Panes-as-Widgets MANDATE landed the shell as
//! `DevToolsRoot` (`inner/window_widget.rs`), whose active-pane state is the
//! `active_tab` reactive `Signal<usize>` mutated by `DevToolsRoot::handle_key`
//! (plain `Cmd+1..4` → `set_active_tab(digit-1)`). There is NO `active_pane::
//! changed` trace event — the reactive mechanism IS the Signal, not a trace
//! (reactive-by-design: a trace event was never the API). So the two input-driven
//! witnesses are RE-POINTED: mount-free, they dispatch a real `Cmd+N` `KeyDown`
//! through `DevToolsRoot`'s own `Widget::handle` and assert the `active_tab`
//! Signal transitioned. The "tab click" surface was the tab strip, now replaced
//! by the rail + `Cmd+N` hotkeys that funnel through the SAME `set_active_tab`
//! Signal; the reactive Signal is the kept invariant.
//!
//! The persistence witness now opens, closes and recreates the actual inspector
//! runtime through the production dispatcher, retaining session selection.
//!
//! Band-aid immunity: reverting the `Cmd+1..4 → set_active_tab` arm of
//! `handle_key` leaves `active_tab` at its prior value → the two re-pointed
//! witnesses re-RED.

#![cfg(all(feature = "devtools", feature = "widget-body"))]
#![forbid(unsafe_code)]

use openapp_devtools::DevToolsRoot;
use openapp_platform::{Key, Modifiers};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Dispatch a plain `Cmd+<digit>` `KeyDown` to `root` through its REAL
/// `Widget::handle` — the exact handler `Runtime::dispatch_event_inner` calls
/// (downcast-free) — over a minimal legacy `EventCtx`. `handle_key` maps a plain
/// `Cmd+N` (1..=4) to `set_active_tab(N-1)`.
fn dispatch_cmd_digit(root: &DevToolsRoot, digit: char) {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let event = openapp_platform::input_recipe::KeyDown {
        key: Key::Character(digit.to_string()),
        modifiers: Modifiers::NONE.with_cmd(true),
        repeat: false,
    }
    .build();
    let _ = root.handle(&mut ctx, &event);
}

// dr-02 re-point — Cmd+1 selects pane index 0 (the canonical macOS 1-based
// hotkey → 0-based index), observed on the `active_tab` reactive Signal.
#[test]
fn cmd_1_keystroke_switches_to_pane_index_1() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let root = openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            });
            // Park the active tab at a NON-default index first (Cmd+3 → index 2)
            // so the subsequent Cmd+1 transition to index 0 is observable.
            dispatch_cmd_digit(&root, '3');
            assert_eq!(
                root.active_tab(),
                2,
                "[dr-02 precondition] Cmd+3 must park active_tab at index 2"
            );

            dispatch_cmd_digit(&root, '1');
            assert_eq!(
                root.active_tab(),
                0,
                "[dr-02, was P4.26n-b red_until_carrier=P4.27b] a plain Cmd+1 \
                 KeyDown into DevToolsRoot::handle must transition the active-pane \
                 reactive Signal to pane index 0 (1-based hotkey → 0-based index). \
                 Band-aid immunity: reverting the Cmd+1..4 → set_active_tab arm of \
                 handle_key leaves active_tab at 2 → this re-REDs."
            );
        });
    });
}

// dr-02 re-point — the "Tab-B click" surface (tab strip) was replaced by the
// rail + Cmd+N hotkeys that funnel through the same set_active_tab Signal; here
// Cmd+2 selects pane index 1 and the reactive Signal transitions from the default.
#[test]
fn active_pane_signal_changes_on_tab_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let root = openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            });
            // Default is index 0 (Frame Flame Graph); Cmd+2 selects index 1.
            assert_eq!(
                root.active_tab(),
                0,
                "[dr-02 precondition] a fresh DevToolsRoot defaults to pane index 0"
            );
            dispatch_cmd_digit(&root, '2');
            assert_eq!(
                root.active_tab(),
                1,
                "[dr-02, was P4.26n-b red_until_carrier=P4.27b] selecting pane B \
                 (Cmd+2, the rail/hotkey successor of the removed tab strip) must \
                 transition the active-pane reactive Signal to pane index 1. \
                 Band-aid immunity: reverting the Cmd+1..4 → set_active_tab arm of \
                 handle_key leaves active_tab at 0 → this re-REDs."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=real opened runtime selection survives teardown and recreation with a fresh platform window id
#[test]
fn active_pane_signal_persists_across_window_close_reopen() {
    on_main(|| {
        let mut inspector = common::lifecycle::Inspector::new();
        inspector.with_root(|root| {
            root.set_active_tab(3);
            root.set_active_group(2);
        });
        assert_eq!(inspector.with_root(|root| root.active_tab()), 3);
        let before = inspector.window;
        inspector.close();
        inspector.open();
        assert_ne!(
            inspector.window, before,
            "reopen must allocate a fresh platform id"
        );
        assert_eq!(inspector.with_root(|root| root.active_tab()), 3);
        assert!(
            !inspector
                .app
                .runtime(inspector.window)
                .unwrap()
                .find(openapp_platform::query::Query::type_name("EventLogPane"))
                .is_empty(),
            "reopened Input workspace must mount EventLogPane"
        );
    });
}
